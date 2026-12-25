//! access/build-audit-log — the security journal.
//!
//! Every security-relevant action appends one event: sign-ins (and
//! failed attempts), permission grants / revokes, household membership
//! changes, share links created / revoked / opened, data exports,
//! permanent deletes, backup restores, copies of the protection keys
//! added or removed, mailboxes connected or removed, and the journal's
//! own purges.
//!
//! Recording is **best-effort and after the fact**: it runs once the
//! action has succeeded, and a failed insert is logged at error level
//! without failing an action that already happened. Nothing can edit or
//! remove an event (the table's triggers refuse it) except the
//! retention purge, which is off unless `DEVOTION_AUDIT_RETENTION_DAYS`
//! is set, and never goes under 90 days.
//!
//! Only instance administrators (`users.is_admin`) read the journal;
//! for anyone else it does not exist (404).

use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::audit::{self, AuditFilter, AuditRow};
use crate::error::AppError;
use crate::services::auth::{CallerIdentity, SubjectType};
use crate::services::pagination::{Page, Pagination, page_of};

/// What happened. Wire strings are stable: they are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditEvent {
    SignIn,
    SignInFailed,
    /// Too many failed attempts: a key is locked (once per episode).
    SignInLocked,
    PermissionGranted,
    PermissionRevoked,
    GroupMemberAdded,
    GroupMemberRemoved,
    ShareLinkCreated,
    ShareLinkRevoked,
    ShareLinkOpened,
    DataExported,
    PermanentlyDeleted,
    BackupRestored,
    AuditPurged,
    DeviceRegistered,
    DevicePaired,
    DeviceRevoked,
    AppPasswordCreated,
    AppPasswordRevoked,
    /// intelligence/open-to-external-agents — a token for an MCP client.
    AgentTokenCreated,
    AgentTokenRevoked,
    /// intelligence/connect-claude-everywhere — one MCP tool call: which
    /// tool, from where; never its arguments or result.
    AgentCalled,
    PasskeyAdded,
    PasskeyRemoved,
    DeviceRequested,
    DeviceRequestApproved,
    DeviceRequestDenied,
    /// access/sign-in-without-password — a recovery link was minted on
    /// the server's command line, then redeemed.
    RecoveryLinkIssued,
    RecoveryLinkUsed,
    /// access/manage-household — the administrator adds a person, who
    /// asks to join from their own device, and is let in or turned
    /// away; a member is removed.
    MemberInvited,
    MemberInvitationRevoked,
    MemberJoinRequested,
    MemberApproved,
    MemberJoinDenied,
    MemberRemoved,
    /// editor/run-action-buttons — an action button ran (its outcome
    /// and, on failure, the step that stopped it).
    ActionRun,
    /// intelligence/configure-models — a model was sent a person's
    /// question or document: who, which model, where it goes (never
    /// the content).
    ModelCalled,
    /// intelligence/answer-questions — a person asked Devotion a
    /// question: how many model rounds and tool calls it took, how many
    /// blocks the answer cited, how it ended (never the question, the
    /// answer or what the tools read).
    QuestionAsked,
    /// capture/photograph-documents — a document was read by the
    /// person's documents model (its type, whether it became an entry
    /// alone; never its name or content).
    DocumentRead,
    /// access/enforce-encryption-tiers — copies of a level key were
    /// stored behind a passkey or the recovery card (one batch, one
    /// gesture); a copy was removed; a new card replaced the old one.
    /// Which passkey, which level, which version: never the copy itself
    /// (no salt, IV, ciphertext, KDF or key id).
    KeyCopiesAdded,
    KeyCopyRemoved,
    RecoveryCardReplaced,
    /// access/enforce-encryption-tiers — a column's protection was lowered
    /// (to ordinary, or YubiKey to Secret): which column, from and to
    /// which level, the passkey that confirmed it. Never a value.
    ColumnProtectionLowered,
    /// capture/sync-mailboxes — a person connected a mailbox, or removed
    /// one (and its copied mails): who and the mailbox address, never
    /// the password.
    MailboxAdded,
    MailboxRemoved,
    /// capture/send-mails — a mail left one of the person's mailboxes:
    /// who and which mailbox (by id), never recipients or subject.
    MailSent,
    /// intelligence/cap-model-spending — the owner changed the
    /// household's monthly cap (from, to); the month's total reached it
    /// (once per month and cap value).
    ModelSpendingCapChanged,
    ModelSpendingCapReached,
    /// intelligence/work-in-my-space — the assistant wrote in a person's
    /// space on their behalf (task, model, action, block ids; never
    /// content); a task's writes were undone (how many, how many kept).
    AssistantActed,
    AssistantUndone,
    /// plugins/declare-capabilities — an administrator approved what a
    /// plugin offers, removed it, or ran one of its actions (which
    /// plugin, which action, whether it was accepted; never the value).
    PluginApproved,
    PluginRemoved,
    PluginActed,
}

impl AuditEvent {
    pub const ALL: [AuditEvent; 53] = [
        Self::SignIn,
        Self::SignInFailed,
        Self::SignInLocked,
        Self::PermissionGranted,
        Self::PermissionRevoked,
        Self::GroupMemberAdded,
        Self::GroupMemberRemoved,
        Self::ShareLinkCreated,
        Self::ShareLinkRevoked,
        Self::ShareLinkOpened,
        Self::DataExported,
        Self::PermanentlyDeleted,
        Self::BackupRestored,
        Self::AuditPurged,
        Self::DeviceRegistered,
        Self::DevicePaired,
        Self::DeviceRevoked,
        Self::AppPasswordCreated,
        Self::AppPasswordRevoked,
        Self::AgentTokenCreated,
        Self::AgentTokenRevoked,
        Self::AgentCalled,
        Self::PasskeyAdded,
        Self::PasskeyRemoved,
        Self::DeviceRequested,
        Self::DeviceRequestApproved,
        Self::DeviceRequestDenied,
        Self::RecoveryLinkIssued,
        Self::RecoveryLinkUsed,
        Self::MemberInvited,
        Self::MemberInvitationRevoked,
        Self::MemberJoinRequested,
        Self::MemberApproved,
        Self::MemberJoinDenied,
        Self::MemberRemoved,
        Self::ActionRun,
        Self::ModelCalled,
        Self::QuestionAsked,
        Self::DocumentRead,
        Self::KeyCopiesAdded,
        Self::KeyCopyRemoved,
        Self::RecoveryCardReplaced,
        Self::ColumnProtectionLowered,
        Self::MailboxAdded,
        Self::MailboxRemoved,
        Self::MailSent,
        Self::ModelSpendingCapChanged,
        Self::ModelSpendingCapReached,
        Self::AssistantActed,
        Self::AssistantUndone,
        Self::PluginApproved,
        Self::PluginRemoved,
        Self::PluginActed,
    ];

    pub fn as_wire_str(self) -> &'static str {
        match self {
            Self::SignIn => "sign_in",
            Self::SignInFailed => "sign_in_failed",
            Self::SignInLocked => "sign_in_locked",
            Self::PermissionGranted => "permission_granted",
            Self::PermissionRevoked => "permission_revoked",
            Self::GroupMemberAdded => "group_member_added",
            Self::GroupMemberRemoved => "group_member_removed",
            Self::ShareLinkCreated => "share_link_created",
            Self::ShareLinkRevoked => "share_link_revoked",
            Self::ShareLinkOpened => "share_link_opened",
            Self::DataExported => "data_exported",
            Self::PermanentlyDeleted => "permanently_deleted",
            Self::BackupRestored => "backup_restored",
            Self::AuditPurged => "audit_purged",
            Self::DeviceRegistered => "device_registered",
            Self::DevicePaired => "device_paired",
            Self::DeviceRevoked => "device_revoked",
            Self::AppPasswordCreated => "app_password_created",
            Self::AppPasswordRevoked => "app_password_revoked",
            Self::AgentTokenCreated => "agent_token_created",
            Self::AgentTokenRevoked => "agent_token_revoked",
            Self::AgentCalled => "agent_called",
            Self::PasskeyAdded => "passkey_added",
            Self::PasskeyRemoved => "passkey_removed",
            Self::DeviceRequested => "device_requested",
            Self::DeviceRequestApproved => "device_request_approved",
            Self::DeviceRequestDenied => "device_request_denied",
            Self::RecoveryLinkIssued => "recovery_link_issued",
            Self::RecoveryLinkUsed => "recovery_link_used",
            Self::MemberInvited => "member_invited",
            Self::MemberInvitationRevoked => "member_invitation_revoked",
            Self::MemberJoinRequested => "member_join_requested",
            Self::MemberApproved => "member_approved",
            Self::MemberJoinDenied => "member_join_denied",
            Self::MemberRemoved => "member_removed",
            Self::ActionRun => "action_run",
            Self::ModelCalled => "model_called",
            Self::QuestionAsked => "question_asked",
            Self::DocumentRead => "document_read",
            Self::KeyCopiesAdded => "key_copies_added",
            Self::KeyCopyRemoved => "key_copy_removed",
            Self::RecoveryCardReplaced => "recovery_card_replaced",
            Self::ColumnProtectionLowered => "column_protection_lowered",
            Self::MailboxAdded => "mailbox_added",
            Self::MailboxRemoved => "mailbox_removed",
            Self::MailSent => "mail_sent",
            Self::ModelSpendingCapChanged => "model_spending_cap_changed",
            Self::ModelSpendingCapReached => "model_spending_cap_reached",
            Self::AssistantActed => "assistant_acted",
            Self::AssistantUndone => "assistant_undone",
            Self::PluginApproved => "plugin_approved",
            Self::PluginRemoved => "plugin_removed",
            Self::PluginActed => "plugin_acted",
        }
    }

    pub fn from_wire_str(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.as_wire_str() == s)
    }

    /// The filter families the viewer offers.
    pub fn category(self) -> &'static str {
        match self {
            Self::SignIn
            | Self::SignInFailed
            | Self::SignInLocked
            | Self::PasskeyAdded
            | Self::PasskeyRemoved
            | Self::RecoveryLinkIssued
            | Self::RecoveryLinkUsed
            | Self::KeyCopiesAdded
            | Self::KeyCopyRemoved
            | Self::RecoveryCardReplaced => "sign_in",
            Self::PermissionGranted
            | Self::PermissionRevoked
            | Self::GroupMemberAdded
            | Self::GroupMemberRemoved
            | Self::MemberInvited
            | Self::MemberInvitationRevoked
            | Self::MemberJoinRequested
            | Self::MemberApproved
            | Self::MemberJoinDenied
            | Self::MemberRemoved => "permissions",
            Self::ShareLinkCreated | Self::ShareLinkRevoked | Self::ShareLinkOpened => "sharing",
            Self::DataExported
            | Self::PermanentlyDeleted
            | Self::ActionRun
            | Self::ModelCalled
            | Self::QuestionAsked
            | Self::DocumentRead
            | Self::ColumnProtectionLowered
            | Self::MailboxAdded
            | Self::MailboxRemoved
            | Self::MailSent
            | Self::ModelSpendingCapChanged
            | Self::ModelSpendingCapReached
            | Self::AssistantActed
            | Self::AssistantUndone => "data",
            Self::BackupRestored
            | Self::AuditPurged
            | Self::PluginApproved
            | Self::PluginRemoved
            | Self::PluginActed => "system",
            Self::DeviceRegistered
            | Self::DevicePaired
            | Self::DeviceRevoked
            | Self::AppPasswordCreated
            | Self::AppPasswordRevoked
            | Self::AgentTokenCreated
            | Self::AgentTokenRevoked
            | Self::AgentCalled
            | Self::DeviceRequested
            | Self::DeviceRequestApproved
            | Self::DeviceRequestDenied => "devices",
        }
    }
}

pub const CATEGORIES: [&str; 6] = [
    "sign_in",
    "permissions",
    "sharing",
    "data",
    "system",
    "devices",
];

/// Who did it.
#[derive(Debug, Clone)]
pub struct Actor {
    kind: &'static str,
    id: Option<Uuid>,
    label: Option<String>,
}

/// Longest email kept from a failed sign-in (RFC 5321 path limit).
const MAX_LABEL_CHARS: usize = 254;

impl Actor {
    /// A signed-in user; the label is their current email.
    pub fn user(id: Uuid) -> Self {
        Self {
            kind: "user",
            id: Some(id),
            label: None,
        }
    }

    /// Whoever holds the caller identity: a user, a device, or a guest
    /// (whose id is the share link's).
    pub fn caller(caller: &CallerIdentity) -> Self {
        let kind = match caller.subject_type {
            SubjectType::User => "user",
            SubjectType::Device => "device",
            SubjectType::Guest => "guest",
        };
        Self {
            kind,
            id: Some(caller.subject_id),
            label: None,
        }
    }

    /// A restricted device acting with its own token.
    pub fn device(device_id: Uuid) -> Self {
        Self {
            kind: "device",
            id: Some(device_id),
            label: None,
        }
    }

    pub fn guest(share_token_id: Uuid) -> Self {
        Self {
            kind: "guest",
            id: Some(share_token_id),
            label: None,
        }
    }

    /// The server itself, or an operator at the command line.
    pub fn system() -> Self {
        Self {
            kind: "system",
            id: None,
            label: None,
        }
    }

    /// Someone who failed to sign in, known only by what they typed.
    /// Kept only when it looks like an email: people type their
    /// password into the email field, and the journal must never hold
    /// one.
    pub fn anonymous(typed_email: &str) -> Self {
        let typed = typed_email.trim();
        let looks_like_email = typed.chars().count() <= MAX_LABEL_CHARS
            && !typed.chars().any(char::is_whitespace)
            && typed.matches('@').count() == 1
            && typed.split('@').all(|part| !part.is_empty())
            && typed
                .rsplit('@')
                .next()
                .is_some_and(|domain| domain.contains('.'));
        Self {
            kind: "anonymous",
            id: None,
            label: looks_like_email.then(|| typed.to_string()),
        }
    }
}

/// Append an event. Never fails the caller: the action it describes
/// already happened, so a failed insert is logged loudly and dropped.
pub async fn record(
    pool: &PgPool,
    event: AuditEvent,
    actor: Actor,
    object_id: Option<Uuid>,
    details: Value,
) {
    tracing::info!(
        target: "audit",
        event = event.as_wire_str(),
        actor_type = actor.kind,
        actor_id = ?actor.id,
        object_id = ?object_id,
        %details,
        "audit event"
    );
    if let Err(e) = audit::insert(
        pool,
        event.as_wire_str(),
        actor.kind,
        actor.id,
        actor.label.as_deref(),
        object_id,
        &details,
    )
    .await
    {
        tracing::error!(event = event.as_wire_str(), error = ?e, "audit event NOT recorded");
    }
}

/// 404 unless `user_id` is an instance administrator: for anyone else
/// the journal does not exist.
pub async fn ensure_admin(pool: &PgPool, user_id: Uuid) -> Result<(), AppError> {
    if audit::is_admin(pool, user_id).await? {
        Ok(())
    } else {
        Err(AppError::NotFound("Resource not found".into()))
    }
}

/// Boot-time: an install always has an administrator (the oldest user
/// when none was designated).
pub async fn ensure_an_admin(pool: &PgPool) -> Result<(), AppError> {
    audit::ensure_an_admin(pool).await
}

pub const MAX_PAGE: i64 = 200;
pub const DEFAULT_PAGE: i64 = 50;

/// A listing request, as validated from the query string.
#[derive(Debug, Default, Clone)]
pub struct ListQuery {
    pub category: Option<String>,
    pub event: Option<String>,
    pub actor_id: Option<Uuid>,
    pub object_id: Option<Uuid>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    /// Where to resume (the shared paging cursor; keyed on the event id).
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntry {
    pub id: i64,
    pub occurred_at: DateTime<Utc>,
    pub event: String,
    pub category: Option<&'static str>,
    pub actor_type: String,
    pub actor_id: Option<Uuid>,
    pub actor_label: Option<String>,
    pub object_id: Option<Uuid>,
    /// Filled by the caller, only for an object the reader may read.
    pub object_title: Option<String>,
    pub details: Value,
}

/// One page of the journal, newest first.
pub async fn list(pool: &PgPool, q: &ListQuery) -> Result<Page<AuditEntry>, AppError> {
    let page = Pagination::<i64>::parse_with(q.cursor.as_deref(), q.limit, DEFAULT_PAGE, MAX_PAGE)?;
    let mut events: Option<Vec<String>> = None;
    if let Some(cat) = q.category.as_deref() {
        if !CATEGORIES.contains(&cat) {
            return Err(AppError::ValidationError(format!(
                "Unknown audit category '{cat}'"
            )));
        }
        events = Some(
            AuditEvent::ALL
                .into_iter()
                .filter(|e| e.category() == cat)
                .map(|e| e.as_wire_str().to_string())
                .collect(),
        );
    }
    if let Some(ev) = q.event.as_deref() {
        let Some(parsed) = AuditEvent::from_wire_str(ev) else {
            return Err(AppError::ValidationError(format!(
                "Unknown audit event '{ev}'"
            )));
        };
        let wire = parsed.as_wire_str().to_string();
        events = Some(match events {
            Some(list) => list.into_iter().filter(|e| *e == wire).collect(),
            None => vec![wire],
        });
    }
    let filter = AuditFilter {
        events,
        actor_id: q.actor_id,
        object_id: q.object_id,
        from: q.from,
        to: q.to,
        before: page.after,
    };
    // One extra row tells whether an older page exists.
    let rows = audit::list(pool, &filter, page.limit + 1).await?;
    let entries = rows.into_iter().map(entry).collect();
    Ok(page_of(entries, page.limit, |e: &AuditEntry| e.id))
}

fn entry(r: AuditRow) -> AuditEntry {
    AuditEntry {
        id: r.id,
        occurred_at: r.occurred_at,
        category: AuditEvent::from_wire_str(&r.event).map(AuditEvent::category),
        event: r.event,
        actor_type: r.actor_type,
        actor_id: r.actor_id,
        actor_label: r.actor_label,
        object_id: r.object_id,
        object_title: None,
        details: r.details,
    }
}

// ---------------- Retention ----------------

/// The trigger's floor: no configuration purges anything younger.
pub const MIN_RETENTION_DAYS: u32 = 90;

#[derive(Debug, Clone)]
pub struct AuditConfig {
    /// `None` keeps every event forever (the default).
    pub retention_days: Option<u32>,
}

impl AuditConfig {
    /// `DEVOTION_AUDIT_RETENTION_DAYS`: days an event is kept. Unset or
    /// `0` keeps everything; values under 90 are raised to 90.
    pub fn from_env() -> Self {
        Self::parse(
            std::env::var("DEVOTION_AUDIT_RETENTION_DAYS")
                .ok()
                .as_deref(),
        )
    }

    pub fn parse(raw: Option<&str>) -> Self {
        let days = match raw.map(str::trim) {
            None | Some("") | Some("0") => None,
            Some(v) => match v.parse::<u32>() {
                Ok(d) if d < MIN_RETENTION_DAYS => {
                    tracing::warn!(
                        value = d,
                        "DEVOTION_AUDIT_RETENTION_DAYS is under {MIN_RETENTION_DAYS} days — using {MIN_RETENTION_DAYS}"
                    );
                    Some(MIN_RETENTION_DAYS)
                }
                Ok(d) => Some(d),
                Err(_) => {
                    tracing::warn!(
                        value = v,
                        "DEVOTION_AUDIT_RETENTION_DAYS is not a whole number of days — keeping the audit log forever"
                    );
                    None
                }
            },
        };
        Self {
            retention_days: days,
        }
    }
}

/// Drop events older than the retention, and say so in the journal.
pub async fn purge(pool: &PgPool, cfg: &AuditConfig) -> Result<u64, AppError> {
    let Some(days) = cfg.retention_days else {
        return Ok(0);
    };
    let deleted = audit::purge_older_than(pool, days.max(MIN_RETENTION_DAYS)).await?;
    if deleted > 0 {
        record(
            pool,
            AuditEvent::AuditPurged,
            Actor::system(),
            None,
            json!({ "deleted": deleted, "retentionDays": days }),
        )
        .await;
    }
    Ok(deleted)
}

/// Purge shortly after boot, then daily.
pub fn spawn_purge(pool: PgPool, cfg: AuditConfig) {
    match cfg.retention_days {
        None => {
            tracing::info!("audit log kept forever (DEVOTION_AUDIT_RETENTION_DAYS unset)");
            return;
        }
        Some(days) => tracing::info!(days, "audit log retention"),
    }
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(90)).await;
        loop {
            match purge(&pool, &cfg).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(deleted = n, "purged old audit events"),
                Err(e) => tracing::warn!(error = ?e, "audit log purge failed"),
            }
            tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
        }
    });
}

// ---------------- Backup restore (command line) ----------------

/// `devotion-server restore` — the journal of the restored database
/// says it was restored, and from which backup. Runs after the restore
/// succeeded, with the server stopped. A backup made before the journal
/// existed has no `audit_events` table: nothing is recorded (the next
/// server start migrates it).
pub async fn record_restore(
    database_url: &str,
    backup_created_at: DateTime<Utc>,
    file_count: u64,
    forced: bool,
) {
    let pool = match sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(database_url)
        .await
    {
        Ok(p) => p,
        Err(e) => {
            tracing::error!(error = ?e, "audit: cannot connect to record the restore");
            return;
        }
    };
    let has_table: Result<(bool,), _> =
        sqlx::query_as("SELECT to_regclass('public.audit_events') IS NOT NULL")
            .fetch_one(&pool)
            .await;
    if matches!(has_table, Ok((true,))) {
        record(
            &pool,
            AuditEvent::BackupRestored,
            Actor::system(),
            None,
            json!({
                "backupCreatedAt": backup_created_at,
                "fileCount": file_count,
                "forced": forced,
            }),
        )
        .await;
    }
    pool.close().await;
}
