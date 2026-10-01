//! capture/photograph-documents — a photo or a PDF becomes a database
//! entry, proposed by the person's documents model and confirmed by them.
//!
//! Three steps, each its own request so the screen can say where it is:
//! 1. `receive` — checks everything that can refuse *before* keeping the
//!    file (a model chosen, a type it reads, a database the person may
//!    write), then stores the upload and opens a capture that only this
//!    person can confirm.
//! 2. `read` — sends the document, and the databases the person may
//!    write (their columns and select options, never a protected
//!    column), to the model, and validates its proposal against the real
//!    schema. When the database lets documents in alone and every field
//!    is sure, the entry is created here.
//! 3. `confirm` — the entry, through the normal entry-creation path
//!    (validation, idempotent client id), with the original file in its
//!    body, unmodified. The confirmed values are kept as an example for
//!    that database (`document_examples`, redacted), put back in the
//!    prompt next time.
//!
//! PDFs: their text is extracted here (`pdf-extract`, pure Rust); a
//! scanned PDF without a text layer is refused (`DOCUMENT_PDF_NO_TEXT`).
//! Pages are not rendered to images.

use std::collections::BTreeMap;

use base64::Engine;
use futures_util::StreamExt;
use serde::Serialize;
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use devotion_shared::models::property::{Property, PropertyType};

use crate::db::blocks::{self, BlockRow, NewBlockIdentity};
use crate::db::documents::{self as store, CaptureRow, ExampleRow};
use crate::db::files::FileRow;
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::auth::CallerIdentity;
use crate::services::llm::redact;
use crate::services::llm::types::{
    ChatEvent, ChatMessage, ChatRequest, ContentPart, LlmError, LlmErrorCode, ToolSpec,
};
use crate::services::llm::{LlmEngine, Purpose, ResolvedModel, providers::Capability};
use crate::services::permission_service::{self, PermissionGraph, Relation};
use crate::services::{block_service, collection_service, file_service};

/// Largest document accepted (a phone photo, a scanned invoice).
pub const MAX_DOCUMENT_BYTES: usize = 20 * 1024 * 1024;
/// Text of a PDF sent to the model, at most.
pub const MAX_PDF_TEXT_CHARS: usize = 30_000;
/// Confirmed examples kept per person and database.
pub const EXAMPLES_KEPT: i64 = 5;
/// Examples put in the prompt per database.
pub const EXAMPLES_IN_PROMPT: usize = 3;
const MAX_SUMMARY_CHARS: usize = 200;
const MAX_REASON_CHARS: usize = 500;

/// Image types a vision model reads. Anything else an upload accepts
/// (HEIC, TIFF, BMP…) is refused rather than sent to fail upstream.
const VISION_TYPES: [&str; 4] = ["image/jpeg", "image/png", "image/webp", "image/gif"];

pub const TYPE_UNSUPPORTED: &str = "DOCUMENT_TYPE_UNSUPPORTED";
pub const PDF_UNREADABLE: &str = "DOCUMENT_PDF_UNREADABLE";
pub const PDF_NO_TEXT: &str = "DOCUMENT_PDF_NO_TEXT";
pub const NO_DATABASE: &str = "DOCUMENT_NO_WRITABLE_DATABASE";
pub const ANSWER_UNREADABLE: &str = "DOCUMENT_ANSWER_UNREADABLE";
pub const TOO_LARGE: &str = "VALIDATION_ERROR_FILE_TOO_LARGE";

const TOOL: &str = "propose_entry";

// ---------------------------------------------------------------- kinds

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Image,
    Pdf,
}

/// What the bytes are, by their magic bytes (never the declared type).
pub fn classify(bytes: &[u8]) -> Result<(Kind, String), AppError> {
    let detected = infer::get(bytes).map(|k| k.mime_type().to_string());
    match detected.as_deref() {
        Some("application/pdf") => Ok((Kind::Pdf, "application/pdf".into())),
        Some(m) if VISION_TYPES.contains(&m) => Ok((Kind::Image, m.to_string())),
        _ => Err(AppError::refused(
            TYPE_UNSUPPORTED,
            "only JPEG, PNG, WebP, GIF images and PDF files can be read",
        )),
    }
}

/// The text layer of a PDF, capped. `pdf-extract` panics on some
/// malformed files: it runs on a blocking thread behind `catch_unwind`.
pub async fn pdf_text(bytes: Vec<u8>) -> Result<String, AppError> {
    let extracted = tokio::task::spawn_blocking(move || {
        std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem(&bytes))
    })
    .await
    .map_err(|e| AppError::internal("PDF extraction task failed", e))?;
    let text = match extracted {
        Ok(Ok(text)) => text,
        Ok(Err(e)) => {
            tracing::info!(error = %e, "PDF text extraction refused");
            return Err(AppError::refused(
                PDF_UNREADABLE,
                "the PDF could not be read",
            ));
        }
        Err(_) => {
            return Err(AppError::refused(
                PDF_UNREADABLE,
                "the PDF could not be read",
            ));
        }
    };
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Err(AppError::refused(
            PDF_NO_TEXT,
            "the PDF has no text (a scan?); send a photo instead",
        ));
    }
    Ok(text.chars().take(MAX_PDF_TEXT_CHARS).collect())
}

// ---------------------------------------------------------- databases

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfferedColumn {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: PropertyType,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfferedDatabase {
    pub id: Uuid,
    pub name: String,
    pub columns: Vec<OfferedColumn>,
    pub auto_create: bool,
}

/// The columns a model may fill: typed-in values and choices. Never a
/// protected column (its value must be encrypted on the device), a
/// computed one, a link or a file.
fn offered_columns(schema: &[Property]) -> Vec<OfferedColumn> {
    schema
        .iter()
        .filter(|p| p.protection.is_none())
        .filter(|p| {
            matches!(
                p.property_type,
                PropertyType::Text
                    | PropertyType::Number
                    | PropertyType::Date
                    | PropertyType::Boolean
                    | PropertyType::Select
                    | PropertyType::MultiSelect
            )
        })
        .map(|p| OfferedColumn {
            name: p.name.clone(),
            kind: p.property_type,
            options: p.options.iter().map(|o| o.name.clone()).collect(),
        })
        .collect()
}

fn offered(row: &BlockRow) -> Option<OfferedDatabase> {
    let schema = collection_service::parse_schema(&row.properties).ok()?;
    let name = redact::prompt_value(row.properties.get("title").unwrap_or(&Value::Null))
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default();
    Some(OfferedDatabase {
        id: row.id,
        name,
        columns: offered_columns(&schema),
        auto_create: auto_create_of(row),
    })
}

fn auto_create_of(row: &BlockRow) -> bool {
    row.properties
        .get("documentAutoCreate")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// Every alive database the caller may **write** (a reader cannot file a
/// document there, so it is never offered to the model).
pub async fn writable_databases(
    pool: &PgPool,
    graph: &PermissionGraph,
    caller: &CallerIdentity,
) -> Result<Vec<OfferedDatabase>, AppError> {
    let rows =
        blocks::list_blocks_with_properties_containing(pool, "collection", json!({})).await?;
    let mut out = Vec::new();
    for row in rows {
        if permission_service::ensure_role(graph, caller, row.id, Relation::Editor)
            .await
            .is_ok()
            && let Some(db) = offered(&row)
        {
            out.push(db);
        }
    }
    Ok(out)
}

// ------------------------------------------------------------ prompt

const SYSTEM: &str = "You file a person's documents (invoices, receipts, letters, certificates…) \
into one of their databases. Read the document, choose the database it belongs to, and fill its \
columns. Call the tool `propose_entry` exactly once.\n\
Rules:\n\
- Use only the databases and column names listed below, spelled exactly.\n\
- A select or multi-select column takes only its listed options.\n\
- Dates as YYYY-MM-DD. Numbers as plain numbers (12.5, no currency sign).\n\
- Mark a field `unsure` whenever you are not certain (blurry, ambiguous, guessed); `sure` only \
when the document says it plainly.\n\
- Leave out a column the document does not answer.\n\
- `summary`: who issued the document and what it is, in a few words (\"EDF electricity invoice\").\n\
- `reason`: one short sentence on why this database.";

fn tool_spec() -> ToolSpec {
    let confidence = json!({ "type": "string", "enum": ["sure", "unsure"] });
    ToolSpec {
        name: TOOL.into(),
        description: "Propose the database entry this document becomes.".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "databaseId": { "type": "string" },
                "databaseConfidence": confidence,
                "title": { "type": "string" },
                "titleConfidence": confidence,
                "summary": { "type": "string" },
                "reason": { "type": "string" },
                "fields": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "column": { "type": "string" },
                            "value": {},
                            "confidence": confidence
                        },
                        "required": ["column", "value", "confidence"]
                    }
                }
            },
            "required": ["databaseId", "databaseConfidence", "title", "titleConfidence", "summary", "fields"]
        }),
    }
}

/// The databases block of the system prompt, with each database's past
/// confirmed documents (newest first, `EXAMPLES_IN_PROMPT` at most).
pub fn describe_databases(dbs: &[OfferedDatabase], examples: &[ExampleRow]) -> String {
    let mut out = String::from("Databases:\n");
    for db in dbs {
        let columns: Vec<Value> = db
            .columns
            .iter()
            .map(|c| {
                let mut v = json!({ "name": c.name, "type": c.kind });
                if !c.options.is_empty() {
                    v["options"] = json!(c.options);
                }
                v
            })
            .collect();
        out.push_str(&json!({ "id": db.id, "name": db.name, "columns": columns }).to_string());
        out.push('\n');
        let mine: Vec<&ExampleRow> = examples
            .iter()
            .filter(|e| e.collection_id == db.id)
            .take(EXAMPLES_IN_PROMPT)
            .collect();
        if !mine.is_empty() {
            out.push_str(
                "  Documents this person filed here before, with the values they confirmed:\n",
            );
            for e in mine {
                out.push_str(&format!(
                    "  - {} → {}\n",
                    json!(e.summary),
                    json!({ "title": e.title, "values": e.values })
                ));
            }
        }
    }
    out
}

pub enum DocumentInput {
    Image { media_type: String, data: Vec<u8> },
    PdfText(String),
}

pub fn build_request(
    dbs: &[OfferedDatabase],
    examples: &[ExampleRow],
    doc: DocumentInput,
) -> ChatRequest {
    let content = match doc {
        DocumentInput::Image { media_type, data } => vec![
            ContentPart::text("Here is the document (a photo or scan)."),
            ContentPart::Image {
                media_type,
                data: base64::engine::general_purpose::STANDARD.encode(data),
            },
        ],
        DocumentInput::PdfText(text) => {
            vec![ContentPart::text(format!(
                "Here is the text of the document (a PDF):\n\n{text}"
            ))]
        }
    };
    ChatRequest {
        system: Some(format!("{SYSTEM}\n\n{}", describe_databases(dbs, examples))),
        messages: vec![ChatMessage::User { content }],
        tools: vec![tool_spec()],
        max_tokens: Some(1500),
        temperature: Some(0.0),
    }
}

/// The proposal in a model's answer: the tool call's arguments, or a
/// JSON object in the text for a model that answered in prose.
pub fn proposal_from_answer(
    text: &str,
    calls: &[crate::services::llm::types::ToolCall],
) -> Option<Value> {
    if let Some(call) = calls.iter().find(|c| c.name == TOOL) {
        return Some(call.arguments.clone()).filter(|v| v.is_object() && v.get("_raw").is_none());
    }
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    serde_json::from_str::<Value>(text.get(start..=end)?)
        .ok()
        .filter(Value::is_object)
}

// -------------------------------------------------------- validation

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    Sure,
    Unsure,
}

fn confidence_of(v: Option<&Value>) -> Confidence {
    if v.and_then(Value::as_str) == Some("sure") {
        Confidence::Sure
    } else {
        Confidence::Unsure
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub database_id: Uuid,
    pub database_confidence: Confidence,
    pub title: String,
    pub title_confidence: Confidence,
    pub values: Map<String, Value>,
    /// Per column in `values`, plus columns whose proposed value had to
    /// be dropped (not an option, not a date…): those are `unsure` with
    /// no value, for the person to fill.
    pub confidence: BTreeMap<String, Confidence>,
    pub summary: String,
    pub reason: String,
}

impl Proposal {
    /// Nothing for the person to check: database, title and every field
    /// (and at least one field: a title alone says little of a document).
    pub fn all_sure(&self) -> bool {
        self.database_confidence == Confidence::Sure
            && self.title_confidence == Confidence::Sure
            && !self.title.is_empty()
            && !self.values.is_empty()
            && self.confidence.values().all(|c| *c == Confidence::Sure)
    }
}

fn capped(v: Option<&Value>, max: usize) -> String {
    v.and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .chars()
        .take(max)
        .collect()
}

/// `"1 234,56 €"`, `"12.50"`, `42` → a number.
fn coerce_number(v: &Value) -> Option<Value> {
    if v.is_number() {
        return Some(v.clone());
    }
    let s = v.as_str()?;
    let mut t: String = s
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, ',' | '.' | '-'))
        .collect();
    if t.contains(',') && t.contains('.') {
        // The separator that comes first groups thousands.
        let first = if t.find(',') < t.find('.') { ',' } else { '.' };
        t = t.replace(first, "");
    }
    let t = t.replace(',', ".");
    let n: f64 = t.parse().ok()?;
    serde_json::Number::from_f64(n).map(Value::Number)
}

/// `YYYY-MM-DD`, `DD/MM/YYYY` or RFC 3339 → RFC 3339 (the stored form).
fn coerce_date(v: &Value) -> Option<Value> {
    let s = v.as_str()?.trim();
    if chrono::DateTime::parse_from_rfc3339(s).is_ok() {
        return Some(Value::String(s.to_string()));
    }
    let day = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .or_else(|_| chrono::NaiveDate::parse_from_str(s, "%d/%m/%Y"))
        .ok()?;
    Some(Value::String(format!(
        "{}T00:00:00Z",
        day.format("%Y-%m-%d")
    )))
}

fn coerce_bool(v: &Value) -> Option<Value> {
    if v.is_boolean() {
        return Some(v.clone());
    }
    match v.as_str()?.trim().to_lowercase().as_str() {
        "true" | "yes" | "oui" => Some(Value::Bool(true)),
        "false" | "no" | "non" => Some(Value::Bool(false)),
        _ => None,
    }
}

fn option_named<'a>(col: &'a OfferedColumn, s: &str) -> Option<&'a String> {
    let s = s.trim().to_lowercase();
    col.options.iter().find(|o| o.to_lowercase() == s)
}

/// A proposed value made to fit the column. `None`: it does not fit
/// (dropped, the field becomes `unsure`). The second value is `false`
/// when part of it had to be dropped (a multi-select option unknown).
fn coerce(col: &OfferedColumn, v: &Value) -> Option<(Value, bool)> {
    let fitted = match col.kind {
        PropertyType::Text => match v {
            Value::String(s) => Value::String(s.clone()),
            Value::Number(n) => Value::String(n.to_string()),
            _ => return None,
        },
        PropertyType::Number => coerce_number(v)?,
        PropertyType::Date => coerce_date(v)?,
        PropertyType::Boolean => coerce_bool(v)?,
        PropertyType::Select => {
            let s = v.as_str()?;
            if col.options.is_empty() {
                Value::String(s.to_string())
            } else {
                Value::String(option_named(col, s)?.clone())
            }
        }
        PropertyType::MultiSelect => {
            let items: Vec<String> = match v {
                Value::Array(a) => a
                    .iter()
                    .filter_map(|i| i.as_str().map(str::to_string))
                    .collect(),
                Value::String(s) => s.split(',').map(str::to_string).collect(),
                _ => return None,
            };
            if col.options.is_empty() {
                Value::Array(items.into_iter().map(Value::String).collect())
            } else {
                let kept: Vec<Value> = items
                    .iter()
                    .filter_map(|i| option_named(col, i))
                    .map(|o| Value::String(o.clone()))
                    .collect();
                let whole = kept.len() == items.len();
                if kept.is_empty() {
                    return None;
                }
                return col
                    .kind
                    .validate_value(&Value::Array(kept))
                    .ok()
                    .map(|v| (v, whole));
            }
        }
        _ => return None,
    };
    col.kind
        .validate_value(&fitted)
        .ok()
        .filter(|v| !matches!(v, Value::String(s) if s.is_empty()))
        .map(|v| (v, true))
}

/// The model's proposal checked against the databases offered: unknown
/// columns dropped, values coerced to the column's type, a value that
/// does not fit (not an option, not a date) dropped and its field marked
/// `unsure`. An unknown database falls back to the first one, `unsure`.
/// `dbs` must not be empty.
pub fn validate_proposal(raw: &Value, dbs: &[OfferedDatabase]) -> Proposal {
    let asked = raw
        .get("databaseId")
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s.trim()).ok());
    let (db, db_confidence) = match asked.and_then(|id| dbs.iter().find(|d| d.id == id)) {
        Some(db) => (db, confidence_of(raw.get("databaseConfidence"))),
        None => (&dbs[0], Confidence::Unsure),
    };
    let title = capped(raw.get("title"), block_service::MAX_TITLE_CHARS);
    let title_confidence = if title.is_empty() {
        Confidence::Unsure
    } else {
        confidence_of(raw.get("titleConfidence"))
    };

    let mut values = Map::new();
    let mut confidence = BTreeMap::new();
    for field in raw
        .get("fields")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(name) = field.get("column").and_then(Value::as_str) else {
            continue;
        };
        let Some(col) = db
            .columns
            .iter()
            .find(|c| c.name.to_lowercase() == name.trim().to_lowercase())
        else {
            continue;
        };
        if values.contains_key(&col.name) {
            continue;
        }
        let said = confidence_of(field.get("confidence"));
        match field
            .get("value")
            .filter(|v| !v.is_null())
            .and_then(|v| coerce(col, v))
        {
            Some((v, whole)) => {
                values.insert(col.name.clone(), v);
                confidence.insert(
                    col.name.clone(),
                    if whole { said } else { Confidence::Unsure },
                );
            }
            None => {
                if field.get("value").is_some_and(|v| !v.is_null()) {
                    confidence.insert(col.name.clone(), Confidence::Unsure);
                }
            }
        }
    }
    Proposal {
        database_id: db.id,
        database_confidence: db_confidence,
        title,
        title_confidence,
        values,
        confidence,
        summary: capped(raw.get("summary"), MAX_SUMMARY_CHARS),
        reason: capped(raw.get("reason"), MAX_REASON_CHARS),
    }
}

// ------------------------------------------------------------- steps

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Received {
    pub capture_id: Uuid,
    pub file: FileRow,
    pub model: ResolvedModel,
}

/// Step 1. Refuses before keeping anything: no documents model
/// (`LLM_NOT_CONFIGURED`), a type it cannot read (`DOCUMENT_TYPE_UNSUPPORTED`,
/// an image for a model without vision: `LLM_VISION_UNSUPPORTED`, a PDF
/// without text), no database the person may write.
pub async fn receive(
    pool: &PgPool,
    engine: &LlmEngine,
    graph: &PermissionGraph,
    caller: &CallerIdentity,
    filename: &str,
    bytes: &[u8],
) -> Result<Received, AppError> {
    let user_id = caller.subject_id;
    if bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(AppError::refused(TOO_LARGE, "document too large")
            .with("maxMb", MAX_DOCUMENT_BYTES / (1024 * 1024)));
    }
    let session = engine.open(pool, user_id, Purpose::Documents).await?;
    let (kind, mime) = classify(bytes)?;
    match kind {
        Kind::Image if !session.model.capabilities.contains(&Capability::Vision) => {
            return Err(LlmError::new(
                LlmErrorCode::VisionUnsupported,
                "documents model does not read images",
            )
            .into());
        }
        Kind::Image => {}
        Kind::Pdf => {
            pdf_text(bytes.to_vec()).await?;
        }
    }
    if writable_databases(pool, graph, caller).await?.is_empty() {
        return Err(AppError::refused(
            NO_DATABASE,
            "no database to file the document in",
        ));
    }
    let file = file_service::store_file(pool, filename, &mime, bytes).await?;
    let capture = store::create_capture(pool, user_id, file.id, &mime).await?;
    Ok(Received {
        capture_id: capture.id,
        file,
        model: session.model,
    })
}

async fn capture_of(
    pool: &PgPool,
    capture_id: Uuid,
    user_id: Uuid,
) -> Result<CaptureRow, AppError> {
    store::get_capture_of(pool, capture_id, user_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Document {capture_id} not found")))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadOutcome {
    pub proposal: Proposal,
    pub databases: Vec<OfferedDatabase>,
    pub model: ResolvedModel,
    /// The entry created alone (the database allows it and every field
    /// was sure). `None`: the person confirms.
    pub entry: Option<BlockRow>,
}

/// Step 2. The model reads the document and proposes an entry.
pub async fn read(
    pool: &PgPool,
    engine: &LlmEngine,
    graph: &PermissionGraph,
    caller: &CallerIdentity,
    capture_id: Uuid,
    cancel: CancellationToken,
) -> Result<ReadOutcome, AppError> {
    let user_id = caller.subject_id;
    let capture = capture_of(pool, capture_id, user_id).await?;
    let file = file_service::get_file_metadata(pool, capture.file_id).await?;
    let bytes = file_service::load_file(&file).await?;
    let session = engine.open(pool, user_id, Purpose::Documents).await?;
    let dbs = writable_databases(pool, graph, caller).await?;
    if dbs.is_empty() {
        return Err(AppError::refused(
            NO_DATABASE,
            "no database to file the document in",
        ));
    }
    let ids: Vec<Uuid> = dbs.iter().map(|d| d.id).collect();
    let examples = store::list_examples(pool, user_id, &ids).await?;
    let doc = match classify(&bytes)?.0 {
        Kind::Image => DocumentInput::Image {
            media_type: capture.mime_type.clone(),
            data: bytes,
        },
        Kind::Pdf => DocumentInput::PdfText(pdf_text(bytes).await?),
    };
    let mut events = session
        .stream(build_request(&dbs, &examples, doc), cancel)
        .await?;
    let (mut text, mut calls) = (String::new(), Vec::new());
    while let Some(event) = events.next().await {
        match event? {
            ChatEvent::Text(t) => text.push_str(&t),
            ChatEvent::ToolCall(c) => calls.push(c),
            ChatEvent::Done { .. } => break,
            ChatEvent::Usage(_) => {} // counted by the engine
        }
    }
    let raw = proposal_from_answer(&text, &calls).ok_or_else(|| {
        AppError::refused(ANSWER_UNREADABLE, "the model's answer holds no proposal")
    })?;
    let proposal = validate_proposal(&raw, &dbs);
    store::set_capture_summary(pool, capture.id, &proposal.summary).await?;

    let chosen = dbs.iter().find(|d| d.id == proposal.database_id);
    let mut entry = None;
    if chosen.is_some_and(|d| d.auto_create) && proposal.all_sure() {
        let ident = NewBlockIdentity {
            id: None,
            created_by: Some(user_id),
        };
        let (row, _) = file_entry(
            pool,
            graph,
            &capture,
            &file,
            proposal.database_id,
            Some(proposal.title.clone()),
            proposal.values.clone(),
            ident,
        )
        .await?;
        store::set_capture_entry(pool, capture.id, row.id).await?;
        entry = Some(row);
    }
    audit_service::record(
        pool,
        AuditEvent::DocumentRead,
        Actor::user(user_id),
        Some(proposal.database_id),
        json!({ "captureId": capture.id, "mimeType": capture.mime_type, "autoCreated": entry.is_some() }),
    )
    .await;
    Ok(ReadOutcome {
        proposal,
        databases: dbs,
        model: session.model,
        entry,
    })
}

/// The page-body node that shows the original file.
fn attachment_node(file: &FileRow) -> Value {
    let url = format!("/api/files/{}", file.id);
    if file.mime_type.starts_with("image/") {
        json!({ "type": "img", "url": url, "children": [{ "text": "" }] })
    } else {
        json!({ "type": "file", "url": url, "name": file.filename, "children": [{ "text": "" }] })
    }
}

#[allow(clippy::too_many_arguments)]
async fn file_entry(
    pool: &PgPool,
    graph: &PermissionGraph,
    capture: &CaptureRow,
    file: &FileRow,
    collection_id: Uuid,
    title: Option<String>,
    values: Map<String, Value>,
    ident: NewBlockIdentity,
) -> Result<(BlockRow, bool), AppError> {
    debug_assert_eq!(capture.file_id, file.id);
    let mut extra = Map::new();
    extra.insert(
        "content".into(),
        json!([attachment_node(file), { "type": "p", "children": [{ "text": "" }] }]),
    );
    collection_service::create_entry_as(pool, collection_id, title, values, extra, ident, graph)
        .await
}

/// Step 3. The person's (possibly corrected) entry. The caller checked
/// that they may write `collection_id` (404 otherwise). A capture that is
/// not theirs is 404; one already filed answers with its entry.
#[allow(clippy::too_many_arguments)]
pub async fn confirm(
    pool: &PgPool,
    graph: &PermissionGraph,
    user_id: Uuid,
    capture_id: Uuid,
    collection_id: Uuid,
    title: Option<String>,
    values: Map<String, Value>,
    entry_id: Option<Uuid>,
) -> Result<(BlockRow, bool), AppError> {
    let capture = capture_of(pool, capture_id, user_id).await?;
    if let Some(existing) = capture.entry_id {
        return Ok((blocks::get_block(pool, existing).await?, false));
    }
    let file = file_service::get_file_metadata(pool, capture.file_id).await?;
    let ident = NewBlockIdentity {
        id: entry_id,
        created_by: Some(user_id),
    };
    let (entry, fresh) = file_entry(
        pool,
        graph,
        &capture,
        &file,
        collection_id,
        title,
        values,
        ident,
    )
    .await?;
    if fresh {
        store::set_capture_entry(pool, capture.id, entry.id).await?;
        let kept = redact::prompt_properties(&entry.properties);
        let title = kept.get("title").and_then(Value::as_str).unwrap_or("");
        let values = kept.get("values").cloned().unwrap_or_else(|| json!({}));
        if !capture.summary.is_empty() {
            store::push_example(
                pool,
                user_id,
                collection_id,
                capture.id,
                &capture.summary,
                title,
                &values,
                EXAMPLES_KEPT,
            )
            .await?;
        }
    }
    Ok((entry, fresh))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db(columns: Vec<OfferedColumn>) -> OfferedDatabase {
        OfferedDatabase {
            id: Uuid::new_v4(),
            name: "Factures".into(),
            columns,
            auto_create: false,
        }
    }

    fn col(name: &str, kind: PropertyType, options: &[&str]) -> OfferedColumn {
        OfferedColumn {
            name: name.into(),
            kind,
            options: options.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn invoices() -> OfferedDatabase {
        db(vec![
            col("Montant", PropertyType::Number, &[]),
            col("Date", PropertyType::Date, &[]),
            col("Catégorie", PropertyType::Select, &["Énergie", "Télécom"]),
            col("Payée", PropertyType::Boolean, &[]),
        ])
    }

    #[test]
    fn a_proposal_is_fitted_to_the_real_columns() {
        let dbs = vec![invoices()];
        let raw = json!({
            "databaseId": dbs[0].id.to_string(), "databaseConfidence": "sure",
            "title": "  Facture EDF mars ", "titleConfidence": "sure",
            "summary": "EDF electricity invoice", "reason": "an invoice",
            "fields": [
                { "column": "montant", "value": "1 234,56 €", "confidence": "sure" },
                { "column": "Date", "value": "2026-03-14", "confidence": "sure" },
                { "column": "Catégorie", "value": "énergie", "confidence": "sure" },
                { "column": "Payée", "value": "oui", "confidence": "sure" },
                { "column": "Invented", "value": "x", "confidence": "sure" }
            ]
        });
        let p = validate_proposal(&raw, &dbs);
        assert_eq!(p.title, "Facture EDF mars");
        assert_eq!(p.values["Montant"], json!(1234.56));
        assert_eq!(p.values["Date"], "2026-03-14T00:00:00Z");
        assert_eq!(p.values["Catégorie"], "Énergie");
        assert_eq!(p.values["Payée"], true);
        assert!(!p.values.contains_key("Invented") && !p.confidence.contains_key("Invented"));
        assert!(p.all_sure());
    }

    #[test]
    fn a_value_outside_the_options_is_dropped_and_asks() {
        let dbs = vec![invoices()];
        let raw = json!({
            "databaseId": dbs[0].id.to_string(), "databaseConfidence": "sure",
            "title": "Facture", "titleConfidence": "sure", "summary": "s",
            "fields": [
                { "column": "Catégorie", "value": "Assurance", "confidence": "sure" },
                { "column": "Date", "value": "mid-March", "confidence": "sure" }
            ]
        });
        let p = validate_proposal(&raw, &dbs);
        assert!(!p.values.contains_key("Catégorie") && !p.values.contains_key("Date"));
        assert_eq!(p.confidence["Catégorie"], Confidence::Unsure);
        assert_eq!(p.confidence["Date"], Confidence::Unsure);
        assert!(!p.all_sure());
    }

    #[test]
    fn an_unknown_database_falls_back_unsure() {
        let dbs = vec![invoices(), db(vec![])];
        let raw = json!({ "databaseId": Uuid::new_v4().to_string(), "databaseConfidence": "sure",
                          "title": "x", "titleConfidence": "sure", "fields": [] });
        let p = validate_proposal(&raw, &dbs);
        assert_eq!(p.database_id, dbs[0].id);
        assert_eq!(p.database_confidence, Confidence::Unsure);
        assert!(!p.all_sure());
    }

    #[test]
    fn a_multi_select_keeps_known_options_and_asks_when_one_was_dropped() {
        let dbs = vec![db(vec![col(
            "Tags",
            PropertyType::MultiSelect,
            &["Maison", "Voiture"],
        )])];
        let raw = json!({ "databaseId": dbs[0].id.to_string(), "databaseConfidence": "sure",
                          "title": "x", "titleConfidence": "sure",
                          "fields": [{ "column": "Tags", "value": ["maison", "Vacances"], "confidence": "sure" }] });
        let p = validate_proposal(&raw, &dbs);
        assert_eq!(p.values["Tags"], json!(["Maison"]));
        assert_eq!(p.confidence["Tags"], Confidence::Unsure);
    }

    #[test]
    fn a_prose_answer_still_yields_its_json() {
        let got = proposal_from_answer(
            "Sure! {\"databaseId\": \"x\", \"fields\": []} Hope it helps",
            &[],
        );
        assert_eq!(got.unwrap()["databaseId"], "x");
        assert!(proposal_from_answer("no idea", &[]).is_none());
    }

    #[test]
    fn protected_computed_and_link_columns_are_never_offered() {
        let schema: Vec<Property> = serde_json::from_value(json!([
            { "name": "Montant", "type": "number" },
            { "name": "IBAN", "type": "text", "protection": "secret" },
            { "name": "Total", "type": "formula", "formula": "1" },
            { "name": "Client", "type": "relation", "targetCollectionId": Uuid::new_v4() },
            { "name": "Scan", "type": "file" }
        ]))
        .unwrap();
        let names: Vec<String> = offered_columns(&schema)
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(names, vec!["Montant"]);
    }

    /// A one-page PDF with `text` on it (offsets computed, so lopdf reads it).
    pub(crate) fn tiny_pdf(text: &str) -> Vec<u8> {
        let stream = format!("BT /F1 12 Tf 72 720 Td ({text}) Tj ET");
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
            format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        ];
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, o) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
        }
        let xref = out.len();
        out.extend_from_slice(
            format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
        );
        for off in offsets {
            out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        out
    }

    #[tokio::test]
    async fn a_pdf_gives_its_text_and_garbage_is_refused() {
        let text = pdf_text(tiny_pdf("Facture EDF 42,00")).await.unwrap();
        assert!(text.contains("Facture EDF"), "{text}");
        let err = pdf_text(b"%PDF-1.4 garbage".to_vec()).await.unwrap_err();
        assert_eq!(err.as_refusal().map(|r| r.code), Some(PDF_UNREADABLE));
    }
}
