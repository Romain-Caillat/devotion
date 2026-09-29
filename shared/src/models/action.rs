//! editor/run-action-buttons — the steps an action button runs.
//!
//! The program is stored as JSON inside the button's editor node
//! (`actions` on a `template_button` node) and sent as is to
//! `POST /api/blocks/{hostId}/actions/run`. It is deliberately free of
//! anything editor- or click-specific so that a future trigger
//! (intelligence/automate-workflows: "when an entry is created...")
//! can run the same list of steps through the same service.
//!
//! Shape (version 1):
//!
//! ```json
//! { "version": 1, "steps": [
//!   { "type": "createEntry", "id": "…", "databaseId": "…",
//!     "title": "Réunion {today}", "values": { "Date": "{today}" } },
//!   { "type": "insertTemplate", "id": "…",
//!     "target": { "kind": "previous" }, "templateId": "…" },
//!   { "type": "insertContent", "id": "…",
//!     "target": { "kind": "here" }, "content": [ …editor nodes… ] },
//!   { "type": "open", "id": "…", "target": { "kind": "previous" } }
//! ] }
//! ```
//!
//! Every step has a result block (or none): the block it created, or
//! the block it acted on. `previous` means the latest result so far.
//! Adding a step type or a target kind is additive; changing the
//! meaning of an existing one needs `version: 2` and a reader for 1.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The only version this build reads and writes.
pub const ACTION_PROGRAM_VERSION: u32 = 1;
/// A button is a shortcut, not a script.
pub const MAX_STEPS: usize = 20;
/// Serialized size cap of all inserted content in one program.
pub const MAX_CONTENT_BYTES: usize = 256 * 1024;
const MAX_ID_CHARS: usize = 64;
const MAX_TEXT_CHARS: usize = 1_000;
const MAX_URL_CHARS: usize = 2_048;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActionProgram {
    pub version: u32,
    pub steps: Vec<ActionStep>,
}

/// What a step acts on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Target {
    /// The block that holds the button (the page, or the entry).
    Here,
    /// The latest result of an earlier step.
    Previous,
    /// A chosen page.
    Page { page_id: Uuid },
    /// An address (only for `open`).
    Url { url: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ActionStep {
    /// Insert editor nodes: below the button (`here`), or at the end
    /// of a page (`previous`, `page`).
    InsertContent {
        id: String,
        target: Target,
        content: Vec<serde_json::Value>,
    },
    /// Insert the current body of a template page, read at run time
    /// (the live document, not a copy taken when the step was saved),
    /// where `InsertContent` would insert its nodes.
    InsertTemplate {
        id: String,
        target: Target,
        template_id: Uuid,
    },
    /// A new entry in a database, with preset values (variables
    /// allowed in strings).
    CreateEntry {
        id: String,
        database_id: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default)]
        values: serde_json::Map<String, serde_json::Value>,
    },
    /// A copy of a template page, next to it or under `parent_id`.
    DuplicatePage {
        id: String,
        template_id: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent_id: Option<Uuid>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    /// One property of an entry (`here` or `previous`).
    SetProperty {
        id: String,
        target: Target,
        property: String,
        value: serde_json::Value,
    },
    /// Open a page or an address once the run is over.
    Open { id: String, target: Target },
}

impl ActionStep {
    pub fn id(&self) -> &str {
        match self {
            Self::InsertContent { id, .. }
            | Self::InsertTemplate { id, .. }
            | Self::CreateEntry { id, .. }
            | Self::DuplicatePage { id, .. }
            | Self::SetProperty { id, .. }
            | Self::Open { id, .. } => id,
        }
    }

    /// The wire name of the step type (audit, reports).
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::InsertContent { .. } => "insertContent",
            Self::InsertTemplate { .. } => "insertTemplate",
            Self::CreateEntry { .. } => "createEntry",
            Self::DuplicatePage { .. } => "duplicatePage",
            Self::SetProperty { .. } => "setProperty",
            Self::Open { .. } => "open",
        }
    }
}

/// `true` for an absolute http(s) address: never `javascript:` or
/// `data:`, which would run in the app's origin when opened.
pub fn is_openable_url(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"));
    matches!(rest, Some(host) if !host.is_empty() && !host.starts_with('/'))
        && !raw.chars().any(char::is_control)
        && raw.chars().count() <= MAX_URL_CHARS
}

impl ActionProgram {
    /// Shape rules, the same wherever a program comes from. Returns a
    /// message naming the step (1-based) at fault.
    pub fn validate(&self) -> Result<(), String> {
        if self.version != ACTION_PROGRAM_VERSION {
            return Err(format!(
                "Unsupported action program version {}",
                self.version
            ));
        }
        if self.steps.is_empty() {
            return Err("An action button needs at least one step".into());
        }
        if self.steps.len() > MAX_STEPS {
            return Err(format!("An action button has at most {MAX_STEPS} steps"));
        }
        let mut content_bytes = 0usize;
        let mut seen = std::collections::HashSet::new();
        for (index, step) in self.steps.iter().enumerate() {
            let n = index + 1;
            let id = step.id();
            if id.trim().is_empty() || id.chars().count() > MAX_ID_CHARS {
                return Err(format!("Step {n}: invalid id"));
            }
            if !seen.insert(id) {
                return Err(format!("Step {n}: duplicate id"));
            }
            let target = match step {
                ActionStep::InsertContent {
                    target, content, ..
                } => {
                    if matches!(target, Target::Url { .. }) {
                        return Err(format!(
                            "Step {n}: content cannot be inserted into an address"
                        ));
                    }
                    content_bytes += serde_json::to_vec(content).map(|v| v.len()).unwrap_or(0);
                    Some(target)
                }
                ActionStep::InsertTemplate { target, .. } => {
                    if matches!(target, Target::Url { .. }) {
                        return Err(format!(
                            "Step {n}: content cannot be inserted into an address"
                        ));
                    }
                    Some(target)
                }
                ActionStep::CreateEntry { title, .. } | ActionStep::DuplicatePage { title, .. } => {
                    if title
                        .as_ref()
                        .is_some_and(|t| t.chars().count() > MAX_TEXT_CHARS)
                    {
                        return Err(format!("Step {n}: title too long"));
                    }
                    None
                }
                ActionStep::SetProperty {
                    target, property, ..
                } => {
                    if !matches!(target, Target::Here | Target::Previous) {
                        return Err(format!(
                            "Step {n}: a property is set on this entry or on the previous result"
                        ));
                    }
                    if property.trim().is_empty() || property.chars().count() > MAX_TEXT_CHARS {
                        return Err(format!("Step {n}: invalid property name"));
                    }
                    Some(target)
                }
                ActionStep::Open { target, .. } => {
                    if let Target::Url { url } = target
                        && !is_openable_url(url)
                    {
                        return Err(format!(
                            "Step {n}: only http and https addresses can be opened"
                        ));
                    }
                    Some(target)
                }
            };
            if index == 0 && matches!(target, Some(Target::Previous)) {
                return Err(format!("Step {n}: the first step has no previous result"));
            }
        }
        if content_bytes > MAX_CONTENT_BYTES {
            return Err("The content of an action button is too large".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(v: serde_json::Value) -> Result<ActionProgram, serde_json::Error> {
        serde_json::from_value(v)
    }

    #[test]
    fn a_meeting_program_round_trips() {
        let raw = json!({ "version": 1, "steps": [
            { "type": "createEntry", "id": "a", "databaseId": Uuid::nil(), "title": "Réunion {today}", "values": {} },
            { "type": "insertContent", "id": "b", "target": { "kind": "previous" }, "content": [] },
            { "type": "open", "id": "c", "target": { "kind": "previous" } }
        ]});
        let program = parse(raw.clone()).unwrap();
        program.validate().unwrap();
        assert_eq!(serde_json::to_value(&program).unwrap(), raw);
    }

    #[test]
    fn unknown_types_and_fields_are_refused() {
        assert!(
            parse(json!({ "version": 1, "steps": [{ "type": "sendEmail", "id": "a" }] })).is_err()
        );
        assert!(
            parse(json!({ "version": 1, "steps": [
                { "type": "open", "id": "a", "target": { "kind": "here" }, "extra": 1 }
            ]}))
            .is_err()
        );
    }

    #[test]
    fn the_first_step_cannot_use_a_previous_result() {
        let program = parse(json!({ "version": 1, "steps": [
            { "type": "open", "id": "a", "target": { "kind": "previous" } }
        ]}))
        .unwrap();
        assert!(program.validate().unwrap_err().contains("Step 1"));
    }

    #[test]
    fn only_web_addresses_open() {
        for bad in [
            "javascript:alert(1)",
            "data:text/html,x",
            "https://",
            "//evil.test",
            "ftp://x.test",
        ] {
            assert!(!is_openable_url(bad), "{bad}");
        }
        assert!(is_openable_url("https://example.test/a?b"));
        assert!(is_openable_url("HTTP://example.test"));
    }

    #[test]
    fn a_template_is_never_inserted_into_an_address() {
        let program = parse(json!({ "version": 1, "steps": [
            { "type": "insertTemplate", "id": "a", "templateId": Uuid::nil(),
              "target": { "kind": "url", "url": "https://x.test" } }
        ]}))
        .unwrap();
        assert!(program.validate().is_err());
    }

    #[test]
    fn a_property_is_set_only_on_an_entry_target() {
        let program = parse(json!({ "version": 1, "steps": [
            { "type": "setProperty", "id": "a", "target": { "kind": "url", "url": "https://x.test" },
              "property": "Status", "value": "Done" }
        ]})).unwrap();
        assert!(program.validate().is_err());
    }
}
