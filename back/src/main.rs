mod api;
mod collab;
mod config;
mod db;
mod error;
mod events;
mod services;

use axum::Router;
use axum::routing::{get, post};
use sqlx::postgres::PgPoolOptions;
use tower_http::cors::CorsLayer;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let config = config::Config::from_env()?;

    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await?;

    sqlx::migrate!("./migrations").run(&pool).await?;
    tracing::info!("Database migrations applied successfully");

    // Spawn PostgreSQL LISTEN background task and get the broadcast sender
    let event_sender = events::spawn_block_change_listener(pool.clone());

    // Build GraphQL schema with both pool and event sender as context data
    let schema = api::graphql::build_schema(pool.clone(), event_sender);

    // Real-time collaboration hub — one y-sync BroadcastGroup per page
    let collab_hub = collab::CollabHub::new();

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
        .allow_headers(tower_http::cors::Any);

    // Sub-router for the collab WebSocket route — it needs its own state
    // (CollabHub) distinct from the main router's PgPool state.
    let collab_router: Router = Router::new()
        .route(
            "/api/collab/{page_id}",
            get(collab::collab_ws_handler),
        )
        .with_state(collab_hub);

    let app = Router::new()
        .route("/api/health", get(api::rest::health::health))
        .route(
            "/api/graphql",
            post(graphql_handler).get(graphql_playground),
        )
        .route_service(
            "/api/graphql/ws",
            async_graphql_axum::GraphQLSubscription::new(schema.clone()),
        )
        .route(
            "/api/blocks/pages",
            post(api::rest::blocks::create_page).get(api::rest::blocks::list_pages),
        )
        .route(
            "/api/blocks/pages/tree",
            get(api::rest::blocks::list_page_tree),
        )
        .route(
            "/api/blocks/{id}",
            get(api::rest::blocks::get_block)
                .patch(api::rest::blocks::update_block)
                .delete(api::rest::blocks::delete_block),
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
            "/api/blocks/{page_id}/children",
            post(api::rest::blocks::create_child_block)
                .get(api::rest::blocks::list_children),
        )
        .route(
            // Keep this limit aligned with MAX_SIZE in file_service::store_file
            // (50 MB). The Axum layer has to match or the upload aborts with
            // a misleading error message half-way through the stream.
            "/api/files/upload",
            post(api::rest::files::upload_file).layer(axum::extract::DefaultBodyLimit::max(
                50 * 1024 * 1024,
            )),
        )
        .route(
            "/api/files/{id}",
            get(api::rest::files::get_file),
        )
        .route(
            "/api/files/{id}/metadata",
            get(api::rest::files::get_file_metadata),
        )
        .route(
            "/api/comments",
            post(api::rest::comments::create_comment),
        )
        .route(
            "/api/comments/block/{block_id}",
            get(api::rest::comments::list_block_comments),
        )
        .route(
            "/api/comments/{id}",
            axum::routing::patch(api::rest::comments::update_comment)
                .delete(api::rest::comments::delete_comment),
        )
        .route(
            "/api/comments/discussion/{discussion_id}/resolve",
            axum::routing::patch(api::rest::comments::resolve_discussion),
        )
        .route(
            "/api/unfurl",
            get(api::rest::unfurl::unfurl_url),
        )
        .with_state(pool)
        .merge(collab_router)
        .layer(axum::Extension(schema))
        .layer(cors);

    let addr = format!("0.0.0.0:{}", config.port);
    tracing::info!("Server listening on {addr}");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}

async fn graphql_handler(
    schema: axum::Extension<api::graphql::DevotionSchema>,
    req: async_graphql_axum::GraphQLRequest,
) -> async_graphql_axum::GraphQLResponse {
    schema.execute(req.into_inner()).await.into()
}

async fn graphql_playground() -> impl axum::response::IntoResponse {
    axum::response::Html(
        async_graphql::http::GraphiQLSource::build()
            .endpoint("/api/graphql")
            .finish(),
    )
}
