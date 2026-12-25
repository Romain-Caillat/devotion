mod api;
mod collab;
mod config;
mod db;
mod error;
mod events;
mod middleware;
mod services;

use axum::Router;
use axum::routing::{get, post};
use sqlx::postgres::PgPoolOptions;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Logs go to stderr: stdout belongs to the one-shot commands below,
    // whose output is meant to be piped (`debug-reports | jq`). Colours
    // only on a terminal, never in `docker logs` or a pipe.
    // capture/sync-mailboxes — whatever RUST_LOG says, the IMAP client's
    // own trace (every command it sends, LOGIN and its password
    // included) never reaches the log.
    use std::io::IsTerminal;
    use tracing_subscriber::prelude::*;
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(std::io::stderr)
                .with_ansi(std::io::stderr().is_terminal())
                .with_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
                .with_filter(services::mail::quiet_imap_logs()),
        )
        .init();

    let config = config::Config::from_env()?;
    let backup_config = services::backup_service::BackupConfig::from_env(
        &config.database_url,
        config.token_hmac_key.clone(),
    );

    // One-shot maintenance commands; without one, the server starts.
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => {}
        Some("backup") => return cli_backup(&backup_config).await,
        Some("restore") => return cli_restore(&backup_config, &args[1..]).await,
        Some("reindex") => return cli_reindex(&config.database_url).await,
        Some("recover") => return cli_recover(&config, &args[1..]).await,
        Some("debug-reports") => return cli_debug_reports(&config.database_url, &args[1..]).await,
        Some(other) => {
            return Err(format!(
                "unknown command '{other}' — expected `backup`, `restore <archive> [--force]`, `reindex`, `recover <email>` or `debug-reports [--since <when>] [--limit <n>]`"
            )
            .into());
        }
    }

    // Bound query duration server-side so a client that disconnects in
    // the middle of `with_schema_locked` (or any other transactional
    // helper holding a `SELECT ... FOR UPDATE` row lock) doesn't keep
    // the lock alive until the connection is reclaimed by the pool.
    // 30s is far above any honest read-modify-write we issue today
    // (the worst case is the schema_full integration test) and well
    // below a human noticing a stuck UI.
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .after_connect(|conn, _meta| {
            Box::pin(async move {
                use sqlx::Executor;
                conn.execute("SET statement_timeout = '30s'").await?;
                Ok(())
            })
        })
        .connect(&config.database_url)
        .await?;

    sqlx::migrate!("./migrations").run(&pool).await?;
    tracing::info!("Database migrations applied successfully");

    // access/build-audit-log — someone must be able to read the journal.
    services::audit_service::ensure_an_admin(&pool)
        .await
        .map_err(|e| format!("audit admin check failed: {e:?}"))?;
    // platform/deploy-self-hosted — a fresh install opens the setup
    // screen, guarded by a one-time code printed here.
    let setup_state = services::setup_service::SetupState::init(
        &pool,
        std::env::var("DEVOTION_SETUP_TOKEN").ok(),
    )
    .await
    .map_err(|e| format!("setup state failed: {e:?}"))?;
    if let Some(token) = setup_state.token() {
        tracing::warn!(
            "No account yet. Create the owner account at {}/setup?token={token} (setup code: {token})",
            config.resolve_frontend_origin()
        );
    }
    // intelligence/work-in-my-space — a task this process did not finish
    // is interrupted, never left "running" with nothing running it.
    let interrupted = services::assistant::interrupt_running(&pool, None)
        .await
        .map_err(|e| format!("assistant tasks check failed: {e:?}"))?;
    if interrupted > 0 {
        tracing::info!("{interrupted} assistant task(s) interrupted by the restart");
    }
    // intelligence/configure-models — provider keys are sealed under
    // the configured HMAC key only (never the per-process fallback: a
    // restart would make them unreadable).
    let llm_engine = {
        let key = services::auth::configured_hmac_key(&config).ok();
        if key.is_none() {
            tracing::warn!(
                "DEVOTION_TOKEN_HMAC_KEY is not set: model providers cannot store an API key"
            );
        }
        services::llm::LlmEngine::http(key.as_deref())
    };
    let plugin_config = services::plugin_service::PluginConfig::new(
        services::auth::configured_hmac_key(&config).ok().as_deref(),
    );
    let auth_state = services::auth::AuthState {
        pool: pool.clone(),
        hmac_key: services::auth::resolve_hmac_key(&config),
    };

    // Story 4.2 — load the in-memory permission graph from the
    // `permissions` + `groups` + `group_members` tables and the
    // alive subset of `blocks`. The graph is the canonical resolver
    // source-of-truth for `can_access(user_id, block_id, required)`;
    // service-layer hooks (block create / move / permanent delete +
    // tuple grant / revoke + group member add / remove) keep it in
    // sync incrementally between rebuilds.
    let permission_graph = std::sync::Arc::new(
        services::permission_service::PermissionGraph::build_from_db(&pool)
            .await
            .map_err(|e| format!("permission graph load failed: {e:?}"))?,
    );

    // Story 4.3 — retroactive owner backfill. Idempotent across reboots
    // via the `permissions (object_id, relation, subject_type,
    // subject_id) UNIQUE` constraint; gated on `users` having exactly
    // one row so a multi-user setup never silently re-assigns ownership.
    let backfilled = services::permission_service::backfill_orphan_owners(&pool, &permission_graph)
        .await
        .map_err(|e| format!("permission graph backfill failed: {e:?}"))?;
    if backfilled > 0 {
        tracing::info!(
            "Retroactive owner backfill: assigned {backfilled} pre-4.2 root blocks to bootstrap user"
        );
    }

    services::backup_service::spawn_scheduler(pool.clone(), backup_config.clone());
    services::history_service::spawn_purge(
        pool.clone(),
        services::history_service::HistoryConfig::from_env(),
    );

    services::audit_service::spawn_purge(
        pool.clone(),
        services::audit_service::AuditConfig::from_env(),
    );

    services::upkeep_service::spawn(pool.clone());

    // calendar-server/ingest-external-calendars — periodic refresh of
    // the external calendar subscriptions.
    let external_calendar_config =
        services::external_calendar_service::ExternalCalendarConfig::from_env();
    services::external_calendar_service::spawn_scheduler(
        pool.clone(),
        external_calendar_config.clone(),
    );

    // capture/sync-mailboxes — mailbox copies every few minutes. App
    // passwords are sealed under the configured HMAC key only.
    let mail_config = services::mail::MailConfig::from_env(
        services::auth::configured_hmac_key(&config).ok().as_deref(),
    );
    if mail_config.sealing.is_none() {
        tracing::warn!("DEVOTION_TOKEN_HMAC_KEY is not set: no mailbox can be connected");
    }
    services::mail::spawn_scheduler(pool.clone(), mail_config.clone());
    // capture/send-mails — drafts whose ten seconds are over leave.
    services::mail::send::spawn_outbox(pool.clone(), mail_config.clone());

    // Spawn PostgreSQL LISTEN background task and get the broadcast sender
    let event_sender = events::spawn_block_change_listener(pool.clone());

    // Build GraphQL schema. Story 4.3 — also stuffs the in-memory
    // permission graph into the schema data so per-resolver caller-aware
    // gating + the `block_changed` subscription filter can call
    // `graph.can_access(...)` directly.
    let schema = api::graphql::build_schema(pool.clone(), event_sender, permission_graph.clone());

    // access/rate-limit-sign-in — one in-process throttle for setup,
    // device pairing, passkeys, device requests, recovery links and
    // CalDAV app passwords.
    let sign_in_throttle = services::throttle_service::SignInThrottle::from_env();

    // calendar-server/serve-caldav — the CalDAV surface. Same identity
    // middleware (which lets these paths through: the handler checks
    // Basic + app password itself) and permission graph as the API, but
    // merged after the CORS layer so OPTIONS reaches the handler.
    let dav_router: Router = api::dav::routes()
        .with_state(pool.clone())
        .layer(axum::middleware::from_fn(
            middleware::auth::caller_identity_middleware,
        ))
        .layer(axum::Extension(auth_state.clone()))
        .layer(axum::Extension(permission_graph.clone()))
        .layer(axum::Extension(sign_in_throttle.clone()))
        .layer(TraceLayer::new_for_http());

    // access/sign-in-without-password — the WebAuthn relying party and
    // its pending ceremonies (in memory, like the throttle).
    let passkey_state = services::passkey_service::PasskeyState::from_config(&config);

    let origins: Vec<_> = config
        .allowed_origins
        .iter()
        .filter_map(|o| o.parse().ok())
        .collect();
    let cors = CorsLayer::new()
        .allow_origin(origins)
        .allow_methods([
            axum::http::Method::GET,
            axum::http::Method::POST,
            axum::http::Method::PUT,
            axum::http::Method::DELETE,
            axum::http::Method::OPTIONS,
            axum::http::Method::PATCH,
        ])
        .allow_headers(tower_http::cors::Any)
        // platform/export-data — the app (e.g. the Tauri shell, another
        // origin) reads the download's file name and missing-file count.
        .expose_headers([
            axum::http::header::CONTENT_DISPOSITION,
            axum::http::HeaderName::from_static("x-export-missing-files"),
            axum::http::header::RETRY_AFTER,
        ]);

    // Live-editing WebSocket; its rooms live in
    // `services::live_doc_service::LiveDocs::global()`.
    let collab_router: Router = Router::new()
        .route("/api/collab/{page_id}", get(collab::collab_ws_handler))
        .with_state(pool.clone());

    let app = Router::new()
        // Story 4.1 — session endpoints: refresh + logout. There is no
        // password sign-in (access/sign-in-without-password).
        .route("/api/auth/refresh", post(api::rest::auth::refresh))
        .route("/api/auth/logout", post(api::rest::auth::logout))
        // polish-errors-lang — the signed-in person's interface language.
        .route(
            "/api/me/language",
            axum::routing::put(api::rest::auth::set_language)
                .layer(axum::extract::DefaultBodyLimit::max(1024)),
        )
        // access/sign-in-without-password — passkey sign-in and new-device
        // requests (public), the account's passkeys and the approvals
        // (private; hidden from restricted devices by `device_route`).
        .route(
            "/api/auth/passkey/options",
            post(api::rest::passkeys::sign_in_options),
        )
        .route("/api/auth/passkey", post(api::rest::passkeys::sign_in))
        // access/sign-in-from-app — the installed app signs in through
        // the system sheet: a passkey there gives a code, the app trades
        // it with its secret for a session.
        .route(
            "/api/auth/app-sign-in",
            post(api::rest::passkeys::app_sign_in),
        )
        .route(
            "/api/auth/app-sign-in/exchange",
            post(api::rest::passkeys::app_sign_in_exchange),
        )
        .route(
            "/api/auth/device-requests",
            post(api::rest::device_requests::create),
        )
        .route(
            "/api/auth/device-requests/collect",
            post(api::rest::device_requests::collect),
        )
        // Last-resort recovery links, minted by `devotion-server recover`.
        .route(
            "/api/auth/recover/options",
            post(api::rest::recovery::options)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024)),
        )
        .route(
            "/api/auth/recover",
            post(api::rest::recovery::complete)
                .layer(axum::extract::DefaultBodyLimit::max(64 * 1024)),
        )
        .route(
            "/api/passkeys",
            get(api::rest::passkeys::list).post(api::rest::passkeys::register),
        )
        .route(
            "/api/passkeys/options",
            post(api::rest::passkeys::registration_options),
        )
        .route(
            "/api/passkeys/step-up",
            post(api::rest::passkeys::step_up_options),
        )
        .route(
            "/api/passkeys/{id}",
            axum::routing::patch(api::rest::passkeys::rename).delete(api::rest::passkeys::remove),
        )
        // access/enforce-encryption-tiers — the account's wrapped level
        // keys (ciphertext only; user only, hidden from restricted
        // devices by `device_route`).
        .route(
            "/api/keys",
            get(api::rest::keys::list).post(api::rest::keys::add),
        )
        .route(
            "/api/keys/{id}",
            axum::routing::delete(api::rest::keys::remove),
        )
        // access/manage-household — joining with an invitation (public:
        // the code, then the poll secret, is the grant) and the
        // household's members and invitations (private; hidden from
        // restricted devices by `device_route`).
        .route(
            "/api/auth/join/options",
            post(api::rest::household::join_options)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024)),
        )
        .route(
            "/api/auth/join",
            post(api::rest::household::join).layer(axum::extract::DefaultBodyLimit::max(64 * 1024)),
        )
        .route(
            "/api/auth/join/collect",
            post(api::rest::household::collect)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024)),
        )
        .route(
            "/api/household/members",
            get(api::rest::household::list_members),
        )
        .route(
            "/api/household/members/{user_id}",
            axum::routing::delete(api::rest::household::remove_member),
        )
        .route(
            "/api/household/invitations",
            get(api::rest::household::list_invitations)
                .post(api::rest::household::invite)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024)),
        )
        .route(
            "/api/household/invitations/{id}",
            axum::routing::delete(api::rest::household::revoke_invitation),
        )
        .route(
            "/api/household/invitations/{id}/approve",
            post(api::rest::household::approve),
        )
        .route(
            "/api/household/invitations/{id}/deny",
            post(api::rest::household::deny),
        )
        .route(
            "/api/devices/requests",
            get(api::rest::device_requests::list),
        )
        .route(
            "/api/devices/requests/{id}/approve",
            post(api::rest::device_requests::approve),
        )
        .route(
            "/api/devices/requests/{id}/deny",
            post(api::rest::device_requests::deny),
        )
        // platform/deploy-self-hosted — first-start owner creation.
        .route(
            "/api/setup",
            get(api::rest::setup::status)
                .post(api::rest::setup::complete)
                .layer(axum::extract::DefaultBodyLimit::max(64 * 1024)),
        )
        .route(
            "/api/setup/options",
            post(api::rest::setup::options).layer(axum::extract::DefaultBodyLimit::max(16 * 1024)),
        )
        .route("/api/health", get(api::rest::health::health))
        .route("/api/ready", get(api::rest::health::ready))
        .route("/api/backups/status", get(api::rest::backups::status))
        .route("/api/live", get(api::rest::live::read))
        // plugins/declare-capabilities — administrators only.
        .route(
            "/api/plugins",
            get(api::rest::plugins::list)
                .post(api::rest::plugins::add)
                .layer(axum::extract::DefaultBodyLimit::max(
                    api::rest::plugins::BODY_LIMIT,
                )),
        )
        .route(
            "/api/plugins/{id}",
            axum::routing::delete(api::rest::plugins::remove),
        )
        .route("/api/plugins/{id}/offer", get(api::rest::plugins::offer))
        .route(
            "/api/plugins/{id}/approve",
            post(api::rest::plugins::approve).layer(axum::extract::DefaultBodyLimit::max(
                api::rest::plugins::BODY_LIMIT,
            )),
        )
        .route("/api/plugins/{id}/events", get(api::rest::plugins::events))
        .route(
            "/api/plugins/{id}/action",
            post(api::rest::plugins::action).layer(axum::extract::DefaultBodyLimit::max(
                api::rest::plugins::BODY_LIMIT,
            )),
        )
        // global-query/rebuild-index — rebuild the derived semantic
        // index and follow its progress (signed-in users only).
        .route(
            "/api/semantic-index/status",
            get(api::rest::semantic_index::status),
        )
        .route(
            "/api/semantic-index/rebuild",
            post(api::rest::semantic_index::rebuild),
        )
        // global-query/query-across-databases — one question asked of
        // every readable database (private; hidden from walls).
        .route("/api/global-query", post(api::rest::global_query::query))
        .route(
            "/api/global-query/sources",
            get(api::rest::global_query::sources),
        )
        // global-query/save-global-views — saved cross-database
        // queries, computed on open (private; hidden from walls).
        .route("/api/global-views", post(api::rest::global_views::create))
        .route(
            "/api/global-views/{id}/results",
            get(api::rest::global_views::results),
        )
        .route(
            "/api/global-views/{id}/query",
            axum::routing::put(api::rest::global_views::set_query),
        )
        // platform/report-ui-feedback — reports from the debug picker:
        // any signed-in member sends, administrators list (private;
        // hidden from restricted devices by `device_route`).
        .route(
            "/api/debug-reports",
            post(api::rest::debug_reports::create)
                .get(api::rest::debug_reports::list)
                .layer(axum::extract::DefaultBodyLimit::max(
                    api::rest::debug_reports::BODY_LIMIT,
                )),
        )
        // intelligence/configure-models — providers (owner only), the
        // models anyone may choose, each person's choice, a test
        // question (private; hidden from restricted devices).
        .route(
            "/api/llm/providers",
            get(api::rest::llm::list_providers)
                .post(api::rest::llm::create_provider)
                .layer(axum::extract::DefaultBodyLimit::max(
                    api::rest::llm::BODY_LIMIT,
                )),
        )
        .route(
            "/api/llm/providers/{id}",
            axum::routing::patch(api::rest::llm::update_provider)
                .delete(api::rest::llm::delete_provider)
                .layer(axum::extract::DefaultBodyLimit::max(
                    api::rest::llm::BODY_LIMIT,
                )),
        )
        .route(
            "/api/llm/providers/{id}/test",
            post(api::rest::llm::test_provider),
        )
        .route("/api/llm/models", get(api::rest::llm::available_models))
        // intelligence/cap-model-spending — the household's month and cap
        // (owner), each person's share.
        .route(
            "/api/llm/spending",
            get(api::rest::llm::household_spending)
                .put(api::rest::llm::set_spending_cap)
                .layer(axum::extract::DefaultBodyLimit::max(
                    api::rest::llm::BODY_LIMIT,
                )),
        )
        .route("/api/me/spending", get(api::rest::llm::my_spending))
        .route(
            "/api/llm/try",
            post(api::rest::llm::try_model).layer(axum::extract::DefaultBodyLimit::max(
                api::rest::llm::BODY_LIMIT,
            )),
        )
        .route(
            "/api/me/models",
            get(api::rest::llm::my_models)
                .put(api::rest::llm::set_my_models)
                .layer(axum::extract::DefaultBodyLimit::max(
                    api::rest::llm::BODY_LIMIT,
                )),
        )
        // intelligence/work-in-my-space — the assistant's tasks (private;
        // hidden from restricted devices).
        .route(
            "/api/assistant/tasks",
            get(api::rest::assistant::list)
                .post(api::rest::assistant::start)
                .delete(api::rest::assistant::erase_all)
                .layer(axum::extract::DefaultBodyLimit::max(
                    api::rest::assistant::BODY_LIMIT,
                )),
        )
        .route(
            "/api/assistant/tasks/waiting",
            get(api::rest::assistant::waiting),
        )
        .route(
            "/api/assistant/tasks/{id}",
            get(api::rest::assistant::get).delete(api::rest::assistant::erase_one),
        )
        .route(
            "/api/assistant/tasks/{id}/decide",
            post(api::rest::assistant::decide).layer(axum::extract::DefaultBodyLimit::max(
                api::rest::assistant::DECIDE_BODY_LIMIT,
            )),
        )
        .route(
            "/api/assistant/tasks/{id}/retry",
            post(api::rest::assistant::retry),
        )
        .route(
            "/api/assistant/tasks/{id}/stop",
            post(api::rest::assistant::stop),
        )
        .route(
            "/api/assistant/tasks/{id}/undo",
            post(api::rest::assistant::undo),
        )
        .route(
            "/api/assistant/tasks/{id}/undo-change",
            post(api::rest::assistant::undo_change),
        )
        // intelligence/answer-questions — a question to Devotion, as SSE.
        .route(
            "/api/questions",
            post(api::rest::questions::ask).layer(axum::extract::DefaultBodyLimit::max(
                api::rest::questions::BODY_LIMIT,
            )),
        )
        // capture/photograph-documents — a document read by the person's
        // documents model, then confirmed into an entry (private; hidden
        // from restricted devices).
        .route(
            "/api/documents",
            post(api::rest::documents::receive).layer(axum::extract::DefaultBodyLimit::max(
                api::rest::documents::BODY_LIMIT,
            )),
        )
        .route("/api/documents/{id}/read", post(api::rest::documents::read))
        .route(
            "/api/documents/{id}/confirm",
            post(api::rest::documents::confirm).layer(axum::extract::DefaultBodyLimit::max(
                api::rest::documents::CONFIRM_BODY_LIMIT,
            )),
        )
        // platform/export-data — zip of everything the caller owns.
        .route("/api/export", get(api::rest::export::export_all))
        // access/build-audit-log — read-only, administrators only.
        .route("/api/audit", get(api::rest::audit::list))
        // platform/import-existing-data — preview, then run, an import
        // (Notion export, zip of notes, Markdown or CSV). Large body:
        // the upload is streamed to disk under its own cap.
        .route(
            "/api/import/preview",
            post(api::rest::import::preview).layer(axum::extract::DefaultBodyLimit::max(
                api::rest::import::BODY_LIMIT,
            )),
        )
        .route(
            "/api/import",
            post(api::rest::import::run).layer(axum::extract::DefaultBodyLimit::max(
                api::rest::import::BODY_LIMIT,
            )),
        )
        .route("/api/graphql", {
            // Only expose the GraphiQL playground in debug builds. Release
            // builds serve a 404 on GET /api/graphql so the playground
            // never ships to prod as a UI endpoint.
            #[cfg(debug_assertions)]
            {
                post(graphql_handler).get(graphql_playground)
            }
            #[cfg(not(debug_assertions))]
            {
                post(graphql_handler)
            }
        })
        .route("/api/graphql/ws", get(graphql_ws_handler))
        .route("/api/blocks/pages", post(api::rest::blocks::create_page))
        .route(
            "/api/blocks/pages/tree",
            get(api::rest::blocks::list_page_tree),
        )
        .route(
            "/api/blocks/collections",
            post(api::rest::collections::create_database),
        )
        .route(
            // Story 3.1: create a top-level dashboard block. Same
            // single-resource POST shape as pages and collections.
            "/api/blocks/dashboards",
            post(api::rest::blocks::create_dashboard),
        )
        // Story 3.2: per-dashboard widget collection. POST appends an
        // entry; PATCH/DELETE on a sub-id reconfigure or remove one.
        .route(
            "/api/blocks/{id}/widgets",
            post(api::rest::blocks::add_widget),
        )
        .route(
            "/api/blocks/{id}/widgets/{widget_id}",
            axum::routing::patch(api::rest::blocks::patch_widget)
                .delete(api::rest::blocks::remove_widget),
        )
        // Story 3.4: bulk geometry update for a dashboard's widgets.
        // One round-trip on edit-mode "Done"; locked-tx + strip-then-merge
        // posture matches the per-widget endpoints above.
        .route(
            "/api/blocks/{id}/layout",
            axum::routing::patch(api::rest::blocks::patch_layout),
        )
        .route(
            "/api/blocks/{id}",
            get(api::rest::blocks::get_block)
                .patch(api::rest::blocks::update_block)
                .delete(api::rest::blocks::delete_block),
        )
        // editor/anchor-live-editing-server-side — an editor's Yjs state,
        // merged into the page's live document and stored at once.
        .route(
            "/api/blocks/{id}/live-state",
            post(api::rest::blocks::push_live_state)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        // editor/restore-page-history — a page's versions (read-only;
        // restoring goes through the ordinary PATCH).
        .route("/api/blocks/{id}/history", get(api::rest::history::list))
        .route(
            "/api/blocks/{id}/history/{revision_id}",
            get(api::rest::history::get),
        )
        .route(
            "/api/blocks/{id}/move",
            axum::routing::patch(api::rest::blocks::move_page),
        )
        .route(
            "/api/blocks/{id}/duplicate",
            post(api::rest::blocks::duplicate_page),
        )
        .route(
            "/api/blocks/pages/search",
            get(api::rest::blocks::search_pages),
        )
        .route(
            "/api/blocks/trash",
            get(api::rest::blocks::list_trashed_pages),
        )
        .route(
            "/api/blocks/{id}/restore",
            post(api::rest::blocks::restore_page),
        )
        .route(
            "/api/blocks/{id}/permanent",
            axum::routing::delete(api::rest::blocks::permanent_delete_block),
        )
        .route(
            "/api/blocks/{id}/properties",
            post(api::rest::collections::add_property)
                .patch(api::rest::collections::update_property_tags)
                .delete(api::rest::collections::delete_property),
        )
        .route(
            // access/enforce-encryption-tiers — a column's protection level.
            "/api/blocks/{id}/property-protection",
            axum::routing::put(api::rest::collections::set_property_protection),
        )
        .route(
            // platform/work-offline — what a database lets devices keep.
            "/api/blocks/{id}/offline",
            axum::routing::put(api::rest::collections::set_offline_policy),
        )
        .route(
            // capture/photograph-documents — "create alone when everything is sure".
            "/api/blocks/{id}/document-auto-create",
            axum::routing::put(api::rest::collections::set_document_auto_create),
        )
        .route(
            // Story 2.3: create a database entry under this collection.
            // Body cap at 256 KiB so a runaway client cannot TOAST the
            // `properties` JSONB row with an oversized values payload
            // (see Story 2.2 MAX_TAG_ARRAY_LEN for the equivalent cap on
            // tag arrays).
            "/api/blocks/{id}/entries",
            post(api::rest::collections::create_entry)
                .layer(axum::extract::DefaultBodyLimit::max(256 * 1024)),
        )
        .route(
            // Story 2.3: partial update of an entry's values map. Same
            // 256 KiB body cap as the create path.
            "/api/blocks/{id}/values",
            axum::routing::patch(api::rest::collections::update_entry_values)
                .layer(axum::extract::DefaultBodyLimit::max(256 * 1024)),
        )
        .route(
            // Story 2.4: replace a collection view's filter / sort /
            // groupBy configuration. Same 256 KiB body cap as the
            // Story 2.3 entry routes.
            "/api/blocks/{id}/view-config",
            axum::routing::patch(api::rest::collections::update_view_config)
                .layer(axum::extract::DefaultBodyLimit::max(256 * 1024)),
        )
        .route(
            // Story 2.5: replace a Select property's option list. Same
            // 256 KiB body cap; target is the **collection** id with
            // the property name in the body.
            "/api/blocks/{id}/property-options",
            axum::routing::patch(api::rest::collections::update_property_options)
                .layer(axum::extract::DefaultBodyLimit::max(256 * 1024)),
        )
        .route(
            // compute-columns: change a column's formula, rollup or
            // footer total. Target is the **collection** id with the
            // property name in the body.
            "/api/blocks/{id}/property-calculation",
            axum::routing::patch(api::rest::collections::update_property_calculation)
                .layer(axum::extract::DefaultBodyLimit::max(64 * 1024)),
        )
        .route(
            // Remember the open view on the parent collection. Tiny body
            // (single key), so a small limit is appropriate.
            "/api/blocks/{id}/active-view",
            axum::routing::patch(api::rest::collections::update_active_view)
                .layer(axum::extract::DefaultBodyLimit::max(8 * 1024)),
        )
        // `databases/manage-named-views` — named views: create under a
        // collection, reorder a collection's views, and rename /
        // duplicate / delete one view. Small bodies.
        .route(
            "/api/blocks/{id}/views",
            post(api::rest::collections::create_view)
                .layer(axum::extract::DefaultBodyLimit::max(8 * 1024)),
        )
        .route(
            "/api/blocks/{id}/view-order",
            axum::routing::patch(api::rest::collections::reorder_views)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024)),
        )
        .route(
            "/api/blocks/{id}/view-name",
            axum::routing::patch(api::rest::collections::rename_view)
                .layer(axum::extract::DefaultBodyLimit::max(8 * 1024)),
        )
        .route(
            "/api/blocks/{id}/view-duplicate",
            post(api::rest::collections::duplicate_view),
        )
        .route(
            "/api/blocks/{id}/view",
            axum::routing::delete(api::rest::collections::delete_view),
        )
        // databases/embed-linked-views — a database shown in another
        // page: insert one, replace its settings, copy it (paste).
        .route(
            "/api/blocks/{id}/linked-views",
            post(api::rest::linked_views::create)
                .layer(axum::extract::DefaultBodyLimit::max(8 * 1024)),
        )
        .route(
            "/api/blocks/{id}/linked-view-config",
            axum::routing::patch(api::rest::linked_views::update_config)
                .layer(axum::extract::DefaultBodyLimit::max(256 * 1024)),
        )
        .route(
            "/api/blocks/{id}/linked-view-copy",
            post(api::rest::linked_views::copy)
                .layer(axum::extract::DefaultBodyLimit::max(8 * 1024)),
        )
        // editor/run-action-buttons — run an action button's steps with
        // the clicker's rights. Content is capped at 256 KiB by the model.
        .route(
            "/api/blocks/{id}/actions/run",
            post(api::rest::actions::run).layer(axum::extract::DefaultBodyLimit::max(512 * 1024)),
        )
        .route(
            // Keep this limit aligned with MAX_SIZE in file_service::store_file
            // (50 MB). The Axum layer has to match or the upload aborts with
            // a misleading error message half-way through the stream.
            "/api/files/upload",
            post(api::rest::files::upload_file)
                .layer(axum::extract::DefaultBodyLimit::max(50 * 1024 * 1024)),
        )
        // access/sign-file-urls — bytes only at a signed address; the
        // addresses are handed out per block, to its readers.
        .route("/api/files/{id}", get(api::rest::files::get_file))
        .route(
            "/api/blocks/{id}/file-urls",
            get(api::rest::files::block_file_urls),
        )
        // access/enforce-encryption-tiers — a file attached in clear,
        // swapped for its encrypted upload; the readable copy erased.
        .route(
            "/api/blocks/{id}/protect-file",
            post(api::rest::files::protect_attached_file),
        )
        .route("/api/unfurl", get(api::rest::unfurl::unfurl_url))
        // Story 4.3 — permission grant / revoke / list endpoints.
        // Every handler takes `Access` (identity + permission graph),
        // so service calls can mirror SQL writes into the in-memory
        // graph.
        .route("/api/permissions", post(api::rest::permissions::grant))
        .route(
            "/api/permissions/{tuple_id}",
            axum::routing::delete(api::rest::permissions::revoke),
        )
        .route(
            "/api/permissions/by-object/{object_id}",
            get(api::rest::permissions::list_by_object),
        )
        // Story 4.3 — household group + membership endpoints.
        .route(
            "/api/groups/household",
            post(api::rest::permissions::create_household),
        )
        .route(
            "/api/groups/household/members",
            get(api::rest::permissions::list_household_members),
        )
        .route(
            "/api/groups/{group_id}/members",
            post(api::rest::permissions::add_member),
        )
        .route(
            "/api/groups/{group_id}/members/{user_id}",
            axum::routing::delete(api::rest::permissions::remove_member),
        )
        // Story 4.3 — v1 user picker (minimal {id, email} list).
        .route("/api/users", get(api::rest::permissions::list_users))
        // Story 4.4 — guest sharing-link endpoints. Strict-auth +
        // user-only (a guest can't mint/manage links).
        .route("/api/share-tokens", post(api::rest::share_tokens::create))
        .route(
            "/api/share-tokens/by-object/{object_id}",
            get(api::rest::share_tokens::list_by_object),
        )
        .route(
            "/api/share-tokens/{token_id}",
            axum::routing::delete(api::rest::share_tokens::revoke),
        )
        // access/register-devices — the owner's devices, pairing (public:
        // the new device has no identity yet) and a device's own view.
        .route(
            "/api/devices",
            get(api::rest::devices::list).post(api::rest::devices::create),
        )
        .route("/api/devices/pair", post(api::rest::devices::pair))
        .route("/api/devices/unpair", post(api::rest::devices::unpair))
        .route("/api/devices/me", get(api::rest::devices::me))
        .route(
            "/api/devices/{id}",
            axum::routing::patch(api::rest::devices::rename).delete(api::rest::devices::revoke),
        )
        .route(
            "/api/devices/{id}/pairing",
            post(api::rest::devices::renew_pairing),
        )
        // calendar-server/serve-caldav — per-app passwords for calendar
        // apps (private, user-only). The CalDAV routes themselves are
        // mounted below, outside the CORS layer.
        .route(
            "/api/app-passwords",
            post(api::rest::app_passwords::create).get(api::rest::app_passwords::list),
        )
        .route(
            "/api/app-passwords/{id}",
            axum::routing::delete(api::rest::app_passwords::revoke),
        )
        // intelligence/open-to-external-agents — tokens for MCP clients
        // (private, user-only; an agent token never reaches them).
        .route(
            "/api/agent-tokens",
            post(api::rest::agent_tokens::create)
                .get(api::rest::agent_tokens::list)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024)),
        )
        // intelligence/share-with-agents — the person's agents and what
        // is shared with them.
        .route("/api/agent-access", get(api::rest::agent_tokens::access))
        // intelligence/show-agent-activity — the Activity panel and the
        // "by Claude" mark.
        .route(
            "/api/agent-tokens/{id}/activity",
            get(api::rest::agent_tokens::activity),
        )
        .route(
            "/api/agent-touch/{block_id}",
            get(api::rest::agent_tokens::touch),
        )
        // intelligence/connect-claude-everywhere — OAuth for MCP clients.
        .route(
            "/.well-known/oauth-protected-resource",
            get(api::rest::oauth::protected_resource),
        )
        .route(
            "/.well-known/oauth-protected-resource/api/mcp",
            get(api::rest::oauth::protected_resource),
        )
        .route(
            "/.well-known/oauth-authorization-server",
            get(api::rest::oauth::authorization_server),
        )
        .route(
            "/api/oauth/register",
            post(api::rest::oauth::register).layer(axum::extract::DefaultBodyLimit::max(16 * 1024)),
        )
        .route(
            "/api/oauth/token",
            post(api::rest::oauth::token).layer(axum::extract::DefaultBodyLimit::max(16 * 1024)),
        )
        .route("/api/oauth/client", get(api::rest::oauth::client))
        .route("/api/oauth/approve", post(api::rest::oauth::approve))
        .route(
            "/api/agent-tokens/{id}",
            axum::routing::delete(api::rest::agent_tokens::revoke),
        )
        // calendar-server/ingest-external-calendars — read-only
        // subscriptions to external calendars (private, user-only, owner
        // only; hidden from restricted devices).
        .route(
            "/api/external-calendars",
            get(api::rest::external_calendars::list)
                .post(api::rest::external_calendars::create)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024)),
        )
        .route(
            "/api/external-calendars/events",
            get(api::rest::external_calendars::events),
        )
        .route(
            "/api/external-calendars/{id}",
            axum::routing::delete(api::rest::external_calendars::delete),
        )
        .route(
            "/api/external-calendars/{id}/refresh",
            post(api::rest::external_calendars::refresh),
        )
        // capture/sync-mailboxes — a person's mailboxes, copied
        // read-only (private, user-only, owner only; hidden from
        // restricted devices).
        .route(
            "/api/mailboxes",
            get(api::rest::mailboxes::list)
                .post(api::rest::mailboxes::create)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024)),
        )
        .route(
            "/api/mailboxes/guess",
            post(api::rest::mailboxes::guess)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024)),
        )
        .route(
            "/api/mailboxes/test",
            post(api::rest::mailboxes::test).layer(axum::extract::DefaultBodyLimit::max(16 * 1024)),
        )
        .route(
            "/api/mailboxes/{id}",
            axum::routing::delete(api::rest::mailboxes::delete),
        )
        .route("/api/mailboxes/{id}/sync", post(api::rest::mailboxes::sync))
        .route("/api/mails", get(api::rest::mailboxes::list_mails))
        // capture/mark-mails-read
        .route(
            "/api/mails/unread-count",
            get(api::rest::mailboxes::unread_count),
        )
        .route(
            "/api/mails/{id}/seen",
            axum::routing::put(api::rest::mailboxes::set_seen)
                .layer(axum::extract::DefaultBodyLimit::max(1024)),
        )
        .route("/api/mails/{id}", get(api::rest::mailboxes::get_mail))
        // capture/read-mails-as-sent — what a mail shows on request.
        .route(
            "/api/mails/{id}/inline-images",
            get(api::rest::mailboxes::inline_images),
        )
        .route(
            "/api/mails/{id}/remote-images/{n}",
            get(api::rest::mailboxes::remote_image),
        )
        .route(
            "/api/mails/{id}/attachments/{index}",
            get(api::rest::mailboxes::attachment),
        )
        // capture/send-mails — owner only, trusted devices only.
        .route(
            "/api/mail-drafts",
            post(api::rest::mailboxes::create_draft)
                .layer(axum::extract::DefaultBodyLimit::max(2 * 1024 * 1024)),
        )
        .route(
            "/api/mail-drafts/{id}",
            get(api::rest::mailboxes::get_draft)
                .put(api::rest::mailboxes::update_draft)
                .delete(api::rest::mailboxes::delete_draft)
                .layer(axum::extract::DefaultBodyLimit::max(2 * 1024 * 1024)),
        )
        .route(
            "/api/mail-drafts/{id}/files",
            post(api::rest::mailboxes::add_draft_file)
                .layer(axum::extract::DefaultBodyLimit::max(26 * 1024 * 1024)),
        )
        .route(
            "/api/mail-drafts/{id}/files/{file_id}",
            axum::routing::delete(api::rest::mailboxes::remove_draft_file),
        )
        .route(
            "/api/mail-drafts/{id}/send",
            post(api::rest::mailboxes::send_draft),
        )
        .route(
            "/api/mail-drafts/{id}/cancel",
            post(api::rest::mailboxes::cancel_send),
        )
        .route(
            "/api/mail-recipients",
            get(api::rest::mailboxes::known_people),
        )
        .route(
            "/api/mailboxes/{id}/smtp",
            axum::routing::put(api::rest::mailboxes::set_smtp)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024)),
        )
        .route(
            "/api/mails/{id}/sender-images",
            axum::routing::put(api::rest::mailboxes::sender_images)
                .layer(axum::extract::DefaultBodyLimit::max(1024)),
        )
        .with_state(pool.clone())
        .merge(collab_router)
        // intelligence/open-to-external-agents — the MCP endpoint. Merged
        // inside the caller-identity layer below, which accepts an agent
        // token on this path and nothing else.
        .merge(api::mcp::router(
            pool,
            config.resolve_mcp_allowed_hosts(),
            config.frontend_origin.clone(),
        ))
        .layer(axum::Extension(schema))
        // Story 4.1 — `CallerIdentity` extraction layer. LOOSE by
        // default (no Authorization header → request proceeds without
        // the extension). A bad / expired / revoked token returns 401.
        // The AuthState extension is attached BEFORE the middleware
        // so the middleware can read it.
        .layer(axum::middleware::from_fn(
            middleware::auth::caller_identity_middleware,
        ))
        .layer(axum::Extension(auth_state))
        .layer(axum::Extension(sign_in_throttle))
        .layer(axum::Extension(setup_state))
        .layer(axum::Extension(passkey_state))
        .layer(axum::Extension(backup_config))
        .layer(axum::Extension(
            services::live_service::LiveConfig::from_env(),
        ))
        .layer(axum::Extension(plugin_config))
        .layer(axum::Extension(external_calendar_config))
        .layer(axum::Extension(mail_config))
        .layer(axum::Extension(
            services::debug_report_service::DebugReportsConfig::from_env(),
        ))
        .layer(axum::Extension(
            services::semantic_index_service::RebuildTracker::new(),
        ))
        .layer(axum::Extension(llm_engine))
        // Story 4.2 — `Arc<PermissionGraph>` extension. Handlers read it
        // through the `Access` extractor (a missing graph is a wiring
        // bug → 500) and forward it into the service layer so the
        // in-memory graph stays consistent with PostgreSQL after each
        // lifecycle event.
        .layer(axum::Extension(permission_graph.clone()))
        // Story 4.4 — origin for building guest share-link URLs.
        .layer(axum::Extension(api::rest::share_tokens::FrontendOrigin(
            config.resolve_frontend_origin(),
        )))
        .layer(cors)
        // Root HTTP span per request with method, uri, status, latency.
        // Child spans emitted by handlers automatically hang off this
        // parent so a 3am investigation can walk the full request tree
        // from a single trace id.
        .layer(TraceLayer::new_for_http())
        .merge(dav_router);

    let addr = format!("0.0.0.0:{}", config.port);
    tracing::info!("Server listening on {addr}");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    // The peer address feeds the sign-in throttle (access/rate-limit-sign-in).
    let server = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(stop_asked());
    tokio::select! {
        done = async { server.await } => done?,
        // A request that hangs does not hold the stop back.
        () = async { stop_asked().await; tokio::time::sleep(HTTP_STOP).await } => {}
    }
    // Compose allows a minute in all (`stop_grace_period`).
    services::mail::send::stop_sending(MAIL_STOP).await;
    if let Err(e) = services::live_doc_service::LiveDocs::global()
        .save_all_open()
        .await
    {
        tracing::warn!("open documents not saved on stop: {e:?}");
    }
    tracing::info!("Server stopped");
    Ok(())
}

/// How long requests under way, then a mail being handed over, may take
/// once the server is asked to stop.
const HTTP_STOP: std::time::Duration = std::time::Duration::from_secs(10);
const MAIL_STOP: std::time::Duration = std::time::Duration::from_secs(40);

/// Resolves on SIGTERM (`docker stop`, a deploy). As PID 1 in the
/// container, the server never receives it unless it listens for it.
async fn stop_asked() {
    use tokio::signal::unix::{SignalKind, signal};
    match signal(SignalKind::terminate()) {
        Ok(mut term) => {
            term.recv().await;
        }
        Err(e) => {
            tracing::error!("cannot listen for SIGTERM: {e}");
            std::future::pending::<()>().await;
        }
    }
}

/// `devotion-server backup` — one backup now, same code path as the
/// scheduler (status file included).
async fn cli_backup(
    cfg: &services::backup_service::BackupConfig,
) -> Result<(), Box<dyn std::error::Error>> {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&cfg.database_url)
        .await?;
    let outcome = services::backup_service::run_backup(&pool, cfg).await?;
    println!(
        "Backup written: {} ({} bytes)",
        outcome.archive.display(),
        outcome.size_bytes
    );
    Ok(())
}

/// `devotion-server reindex` — rebuild the semantic index from the
/// blocks. Safe while the server runs: the index is never emptied.
async fn cli_reindex(database_url: &str) -> Result<(), Box<dyn std::error::Error>> {
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect(database_url)
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    let mut last = -1i64;
    let report = services::semantic_index_service::rebuild(&pool, |p| {
        let pct = (p * 100.0).floor() as i64;
        if pct / 10 != last / 10 {
            last = pct;
            println!("Rebuilding semantic index… {pct}%");
        }
        async {}
    })
    .await
    .map_err(|e| format!("semantic index rebuild failed: {e:?}"))?;
    println!(
        "Semantic index rebuilt: {} entries, {} stale rows removed.",
        report.entries, report.removed
    );
    Ok(())
}

/// `devotion-server debug-reports [--since <when>] [--limit <n>]` —
/// platform/report-ui-feedback. Prints the reports sent from the debug
/// picker as a JSON array, newest first, for an agent to read
/// (`docs/debug-reports.md`). `<when>`: RFC 3339, a date, or `12h` / `7d`.
async fn cli_debug_reports(
    database_url: &str,
    args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    const USAGE: &str = "usage: devotion-server debug-reports [--since <rfc3339|YYYY-MM-DD|30m|12h|7d>] [--limit <n>]";
    let mut since = None;
    let mut limit = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--since" => {
                let v = it.next().ok_or(USAGE)?;
                since = Some(
                    services::debug_report_service::parse_since(v, chrono::Utc::now())
                        .ok_or_else(|| format!("cannot read --since '{v}'. {USAGE}"))?,
                );
            }
            "--limit" => {
                let v = it.next().ok_or(USAGE)?;
                limit = Some(
                    v.parse::<i64>()
                        .map_err(|_| format!("cannot read --limit '{v}'. {USAGE}"))?,
                );
            }
            _ => return Err(USAGE.into()),
        }
    }
    // Read-only: no migration. The running server has applied them; a
    // listing is no reason to change the schema.
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(database_url)
        .await?;
    let reports = services::debug_report_service::list(&pool, since, limit)
        .await
        .map_err(|e| format!("{e:?}"))?;
    println!(
        "{}",
        serde_json::to_string_pretty(&services::debug_report_service::to_json(&reports))?
    );
    Ok(())
}

/// `devotion-server recover <email>` — access/sign-in-without-password.
/// Prints a single-use, 15-minute link that lets the browser opening it
/// register a new passkey for that account (and signs it in). The last
/// way back in when every passkey and trusted device is lost; journaled.
async fn cli_recover(
    config: &config::Config,
    args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    let email = match args {
        [email] if !email.starts_with("--") => email,
        _ => return Err("usage: devotion-server recover <email>".into()),
    };
    // The link is checked by the running server: both must hash with
    // the same key, so a missing key is an error here, not a fallback.
    let hmac_key = services::auth::configured_hmac_key(config).map_err(|reason| {
        format!("{reason}. The server would not recognise the link: set it to the server's value.")
    })?;
    if !services::passkey_service::PasskeyState::from_config(config).is_enabled() {
        return Err("passkeys are off on this server (see docs/passkeys.md): the link could not register one".into());
    }
    let origin = config
        .resolve_webauthn_origins()
        .into_iter()
        .next()
        .unwrap_or_else(|| config.resolve_frontend_origin());
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&config.database_url)
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    let link = services::recovery_service::issue(&pool, &hmac_key, email, &origin)
        .await
        .map_err(|e| match e {
            error::AppError::NotFound(msg) => msg,
            other => format!("{other:?}"),
        })?;
    services::audit_service::record(
        &pool,
        services::audit_service::AuditEvent::RecoveryLinkIssued,
        services::audit_service::Actor::system(),
        None,
        serde_json::json!({ "account": link.email, "userId": link.user_id }),
    )
    .await;
    println!(
        "Recovery link for {} (single use, valid until {} UTC):\n\n  {}\n\nOpen it on the device that should get a new passkey. Anyone holding it can take over the account until then.",
        link.email,
        link.expires_at.format("%Y-%m-%d %H:%M"),
        link.url
    );
    Ok(())
}

/// `devotion-server restore <archive> [--force]` — run with the server
/// stopped. The passphrase comes from DEVOTION_BACKUP_PASSPHRASE.
async fn cli_restore(
    cfg: &services::backup_service::BackupConfig,
    args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    let force = args.iter().any(|a| a == "--force");
    let archive = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .ok_or("usage: devotion-server restore <archive> [--force]")?;
    let passphrase = cfg
        .passphrase
        .as_deref()
        .ok_or("set DEVOTION_BACKUP_PASSPHRASE to the passphrase the backup was made with")?;
    let report =
        services::backup_service::restore(cfg, std::path::Path::new(archive), passphrase, force)
            .await?;
    services::audit_service::record_restore(
        &cfg.database_url,
        report.created_at,
        report.file_count,
        force,
    )
    .await;
    println!(
        "Restored the backup of {} ({} uploaded files). Start the server to use it.",
        report.created_at, report.file_count
    );
    if let Some(key) = report.hmac_key_to_install {
        eprintln!(
            "WARNING: this backup was made with a different DEVOTION_TOKEN_HMAC_KEY.\n\
             Share links and sessions from the backup only work once you set:\n\
             DEVOTION_TOKEN_HMAC_KEY={key}"
        );
    }
    Ok(())
}

async fn graphql_handler(
    schema: axum::Extension<api::graphql::DevotionSchema>,
    axum::Extension(caller): axum::Extension<services::auth::CallerIdentity>,
    req: async_graphql_axum::GraphQLRequest,
) -> async_graphql_axum::GraphQLResponse {
    // Bridge the `CallerIdentity` the auth middleware attached into the
    // GraphQL request context so resolvers can read it.
    schema.execute(req.into_inner().data(caller)).await.into()
}

/// Subscriptions: the middleware authenticated the upgrade request
/// (`?access_token=` or `?st=`); hand that identity to the resolvers the
/// same way `graphql_handler` does, so `blockChanged` can filter events.
async fn graphql_ws_handler(
    schema: axum::Extension<api::graphql::DevotionSchema>,
    axum::Extension(caller): axum::Extension<services::auth::CallerIdentity>,
    protocol: async_graphql_axum::GraphQLProtocol,
    upgrade: axum::extract::WebSocketUpgrade,
) -> axum::response::Response {
    let schema = schema.0.clone();
    upgrade
        .protocols(async_graphql::http::ALL_WEBSOCKET_PROTOCOLS)
        .on_upgrade(move |stream| {
            let mut data = async_graphql::Data::default();
            data.insert(caller);
            async_graphql_axum::GraphQLWebSocket::new(stream, schema, protocol)
                .with_data(data)
                .serve()
        })
}

#[cfg(debug_assertions)]
async fn graphql_playground() -> impl axum::response::IntoResponse {
    axum::response::Html(
        async_graphql::http::GraphiQLSource::build()
            .endpoint("/api/graphql")
            .finish(),
    )
}
