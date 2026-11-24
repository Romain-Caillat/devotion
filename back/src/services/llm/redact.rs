//! What block data may go into a prompt. **Every path that puts a
//! block's content in front of a model goes through here** — the
//! questions tools (reading an entry, a page, search results) and the
//! document capture (examples from past entries).
//!
//! The rule is the server's own (MEMORY "Protected values: the server
//! never decrypts"): a protected cell becomes its preview, or nothing
//! when it has none. Never its ciphertext, never an envelope, never a
//! protected file's header.
//!
//! **Not done here, and the caller's job:** permission filtering. Only
//! pass blocks the asking person can read (`Access::visible`,
//! `view_service::list_filtered_entries`, `hide_unreadable_relations`),
//! exactly as the REST path for that person would; this module only
//! strips what nobody may send.

// No caller in the server binary yet: the questions and document
// capture lots are its first users.
#![allow(dead_code)]

use std::future::Future;

use serde_json::{Map, Value};

use crate::services::protected_value::{cleartext, is_envelope};

tokio::task_local! {
    /// intelligence/share-with-agents — set around an external agent's
    /// call (`api::mcp`): there a protected value goes out as nothing,
    /// not even its preview.
    static WITHOUT_PREVIEWS: bool;
}

/// Run `f` with previews of protected values withheld from everything
/// it hands to a model.
pub async fn without_previews<F: Future>(f: F) -> F::Output {
    WITHOUT_PREVIEWS.scope(true, f).await
}

fn previews_withheld() -> bool {
    WITHOUT_PREVIEWS.try_with(|v| *v).unwrap_or(false)
}

/// A value made safe for a prompt: ordinary values as they are (nested
/// objects and arrays cleaned the same way), a protected value as its
/// preview. `None` when nothing of it may be sent.
pub fn prompt_value(value: &Value) -> Option<Value> {
    if is_envelope(value) || is_redacted(value) {
        if previews_withheld() {
            return None;
        }
        return cleartext(value).map(clean);
    }
    Some(clean(value))
}

/// An entry's or page's `properties`, made safe for a prompt: every
/// protected value replaced by its preview or dropped, protected file
/// headers dropped. Keys that are not data (`dav`, view config) are the
/// caller's to leave out.
pub fn prompt_properties(properties: &Value) -> Value {
    clean(properties)
}

fn is_redacted(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|o| o.get("redacted") == Some(&Value::Bool(true)))
}

fn clean(value: &Value) -> Value {
    match value {
        Value::Object(obj) => {
            let mut out = Map::new();
            for (k, v) in obj {
                // A protected attachment's public header: not data.
                if k == "encryption" && v.is_object() {
                    continue;
                }
                if let Some(v) = prompt_value(v) {
                    out.insert(k.clone(), v);
                }
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().filter_map(prompt_value).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CT: &str = "c2VjcmV0LWNpcGhlcnRleHQtYW5kLXRhZw";

    fn envelope(preview: Option<&str>) -> Value {
        let mut v = json!({ "v": 1, "level": "secret", "alg": "A256GCM", "kv": 1,
                            "iv": "AAECAwQFBgcICQoL", "ct": CT });
        if let Some(p) = preview {
            v["preview"] = json!(p);
        }
        v
    }

    #[tokio::test]
    async fn an_external_agent_gets_no_preview() {
        let v = envelope(Some("…99"));
        assert_eq!(prompt_value(&v), Some(json!("…99")));
        let withheld = without_previews(async { prompt_value(&v) }).await;
        assert_eq!(withheld, None);
        let props = json!({ "IBAN": envelope(Some("…99")), "Nom": "Banque" });
        let kept = without_previews(async { prompt_properties(&props) }).await;
        assert_eq!(kept, json!({ "Nom": "Banque" }));
    }

    #[test]
    fn protected_cells_become_their_preview_or_vanish() {
        let props = json!({
            "title": "Carte bancaire",
            "values": {
                "Numéro": envelope(Some("…4521")),
                "Code": envelope(None),
                "Banque": "Crédit Agricole",
                "Montant": 12.5,
                "Déjà masqué": { "v": 1, "level": "secret", "preview": "…99", "redacted": true },
                "Liste": [envelope(Some("a")), "b", envelope(None)],
            },
            "content": [{ "type": "file", "name": "scan.pdf",
                          "encryption": { "v": 1, "alg": "A256GCM", "iv": "AAECAwQFBgcICQoL" } }]
        });
        let out = prompt_properties(&props);
        let text = out.to_string();
        assert!(
            !text.contains(CT) && !text.contains("\"ct\"") && !text.contains("\"iv\""),
            "{text}"
        );
        assert_eq!(out["values"]["Numéro"], "…4521");
        assert!(out["values"].get("Code").is_none());
        assert_eq!(out["values"]["Banque"], "Crédit Agricole");
        assert_eq!(out["values"]["Montant"], 12.5);
        assert_eq!(out["values"]["Déjà masqué"], "…99");
        assert_eq!(out["values"]["Liste"], json!(["a", "b"]));
        assert_eq!(
            out["content"][0],
            json!({ "type": "file", "name": "scan.pdf" })
        );
        assert_eq!(prompt_value(&envelope(None)), None);
    }
}
