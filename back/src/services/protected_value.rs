//! access/enforce-encryption-tiers — the protected value envelope, as
//! the server sees it: an opaque object it validates, stores, copies and
//! strips, and never decrypts (it holds no key).
//!
//! ```json
//! { "v": 1, "level": "secret", "alg": "A256GCM", "kv": 1,
//!   "iv": "<12 bytes, base64url>", "ct": "<ciphertext + tag, base64url>",
//!   "preview": "…4521" }
//! ```
//!
//! - `level` names the user key it is encrypted under (`secret` /
//!   `yubikey`), `kv` that key's version.
//! - `preview` is the clear hint the person typed, of the column's own
//!   type (a date for a date column). It is the ONLY clear part: search,
//!   the semantic index, CalDAV/CardDAV, CSV exports, formulas and the
//!   callers who hold no key (restricted devices, guest links) see it and
//!   nothing else.
//!
//! The client's side is `front/src/lib/crypto/`. The AAD binds the header
//! (`v`, `level`, `kv`), not the block or the column: a duplicated page
//! or a renamed column must still decrypt (see the security model's
//! technical appendix for the trade-off).

use devotion_shared::models::property::{PropertyType, ProtectionLevel};
use serde_json::{Map, Value};

use crate::services::auth::{CallerIdentity, DeviceLevel, SubjectType};

pub const ENVELOPE_VERSION: i64 = 1;
pub const ALG: &str = "A256GCM";
/// A text preview is a hint, not a copy of the value.
pub const MAX_PREVIEW_CHARS: usize = 200;
/// A 10 000-character text value, UTF-8 worst case, in base64url.
const MAX_CT_CHARS: usize = 64 * 1024;
const IV_BYTES: usize = 12;
const TAG_BYTES: usize = 16;

/// True for a stored envelope (or anything shaped like one: the `ct`
/// key is the marker). Everything that reads a value as data goes
/// through `cleartext` instead of looking at an envelope.
pub fn is_envelope(value: &Value) -> bool {
    value.as_object().is_some_and(|o| o.contains_key("ct"))
}

/// The level an envelope claims, when it is one.
pub fn level_of(value: &Value) -> Option<ProtectionLevel> {
    if !is_envelope(value) {
        return None;
    }
    value
        .get("level")
        .and_then(Value::as_str)
        .and_then(ProtectionLevel::from_wire_str)
}

/// What a reader that cannot decrypt may use of a stored value: the
/// value itself when it is ordinary, its preview when it is protected
/// (`None` when it has none).
pub fn cleartext(value: &Value) -> Option<&Value> {
    if is_envelope(value) || is_redacted(value) {
        value.get("preview").filter(|p| !p.is_null())
    } else {
        Some(value)
    }
}

fn is_redacted(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|o| o.get("redacted") == Some(&Value::Bool(true)))
}

fn b64url_len_ok(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn decoded_len(s: &str) -> usize {
    s.len() * 3 / 4
}

/// Check an incoming envelope for a column of `ptype`, and return it
/// canonical (its preview canonicalised like a clear value of that type).
/// Unknown keys are refused: a stray field could carry clear text.
pub fn validate(value: &Value, ptype: PropertyType) -> Result<Value, String> {
    let obj = value
        .as_object()
        .ok_or("a protected value must be an object")?;
    const KEYS: [&str; 7] = ["v", "level", "alg", "kv", "iv", "ct", "preview"];
    if let Some(k) = obj.keys().find(|k| !KEYS.contains(&k.as_str())) {
        return Err(format!("unknown key '{k}' in a protected value"));
    }
    if !ptype.is_protectable() {
        return Err("this column type cannot hold a protected value".into());
    }
    if obj.get("v").and_then(Value::as_i64) != Some(ENVELOPE_VERSION) {
        return Err("unsupported protected value version".into());
    }
    let level = obj
        .get("level")
        .and_then(Value::as_str)
        .and_then(ProtectionLevel::from_wire_str)
        .ok_or("protected value level must be 'secret' or 'yubikey'")?;
    if obj.get("alg").and_then(Value::as_str) != Some(ALG) {
        return Err(format!("protected value alg must be '{ALG}'"));
    }
    let kv = obj
        .get("kv")
        .and_then(Value::as_i64)
        .filter(|k| *k >= 1 && *k <= i64::from(i32::MAX));
    let kv = kv.ok_or("protected value kv must be a positive key version")?;
    let iv = obj.get("iv").and_then(Value::as_str).unwrap_or("");
    if !b64url_len_ok(iv) || iv.len() != 16 || decoded_len(iv) != IV_BYTES {
        return Err("protected value iv must be 12 bytes in base64url".into());
    }
    let ct = obj.get("ct").and_then(Value::as_str).unwrap_or("");
    if !b64url_len_ok(ct) || ct.len() > MAX_CT_CHARS || decoded_len(ct) < TAG_BYTES {
        return Err("protected value ct must be base64url ciphertext".into());
    }
    let mut out = Map::new();
    out.insert("v".into(), Value::from(ENVELOPE_VERSION));
    out.insert("level".into(), Value::from(level.as_wire_str()));
    out.insert("alg".into(), Value::from(ALG));
    out.insert("kv".into(), Value::from(kv));
    out.insert("iv".into(), Value::from(iv));
    out.insert("ct".into(), Value::from(ct));
    match obj.get("preview") {
        None | Some(Value::Null) => {}
        Some(p) => {
            let canonical = ptype
                .validate_value(p)
                .map_err(|e| format!("preview: {e}"))?;
            if canonical
                .as_str()
                .is_some_and(|s| s.chars().count() > MAX_PREVIEW_CHARS)
            {
                return Err(format!("preview exceeds {MAX_PREVIEW_CHARS} characters"));
            }
            if canonical.as_str() != Some("") {
                out.insert("preview".into(), canonical);
            }
        }
    }
    Ok(Value::Object(out))
}

/// Check the envelope of an encrypted upload: the value envelope minus
/// `ct` (the ciphertext is the file itself). The preview is free text.
pub fn validate_file_header(value: &Value) -> Result<Value, String> {
    let obj = value.as_object().ok_or("encryption must be an object")?;
    if obj.contains_key("ct") {
        return Err("an encrypted file's ciphertext is the file, not a field".into());
    }
    let mut with_ct = obj.clone();
    // Stand-in ciphertext so the one validator checks the header.
    with_ct.insert("ct".into(), Value::from("AAAAAAAAAAAAAAAAAAAAAA"));
    let mut out = validate(&Value::Object(with_ct), PropertyType::Text)?;
    if let Some(o) = out.as_object_mut() {
        o.remove("ct");
    }
    Ok(out)
}

/// Whether this caller may receive ciphertext. Only a signed-in person
/// holds keys; a restricted device and a guest link hold none, so they
/// get the preview and never the ciphertext (the security model's third
/// filter on restricted devices).
pub fn caller_holds_keys(caller: &CallerIdentity) -> bool {
    caller.subject_type == SubjectType::User && caller.device_level == DeviceLevel::Trusted
}

/// The shape a keyless caller receives in place of an envelope:
/// `{v, level, preview?, redacted: true}` — no `alg`, `iv`, `ct`.
pub fn redact(value: &Value) -> Value {
    let mut out = Map::new();
    out.insert(
        "v".into(),
        value
            .get("v")
            .cloned()
            .unwrap_or(Value::from(ENVELOPE_VERSION)),
    );
    if let Some(level) = value.get("level") {
        out.insert("level".into(), level.clone());
    }
    if let Some(p) = value.get("preview").filter(|p| !p.is_null()) {
        out.insert("preview".into(), p.clone());
    }
    out.insert("redacted".into(), Value::Bool(true));
    Value::Object(out)
}

/// Replace every envelope in an entry's `values` by its redacted form.
pub fn redact_values(properties: &mut Value) {
    let Some(values) = properties.get_mut("values").and_then(Value::as_object_mut) else {
        return;
    };
    for v in values.values_mut() {
        if is_envelope(v) {
            *v = redact(v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn env() -> Value {
        json!({ "v": 1, "level": "secret", "alg": "A256GCM", "kv": 1,
                "iv": "AAECAwQFBgcICQoL", "ct": "c2VjcmV0LWNpcGhlcnRleHQtYW5kLXRhZw", "preview": "…4521" })
    }

    #[test]
    fn a_well_formed_envelope_passes_and_keeps_its_preview() {
        let out = validate(&env(), PropertyType::Text).unwrap();
        assert_eq!(out["preview"], "…4521");
        assert_eq!(out["ct"], env()["ct"]);
    }

    #[test]
    fn a_stray_key_could_carry_clear_text_and_is_refused() {
        let mut e = env();
        e["plain"] = json!("FR76 3000 6000 0112 3456 7890 189");
        assert!(validate(&e, PropertyType::Text).is_err());
    }

    #[test]
    fn bad_headers_are_refused() {
        for (k, v) in [
            ("level", json!("vault")),
            ("alg", json!("none")),
            ("v", json!(2)),
            ("kv", json!(0)),
            ("iv", json!("short")),
            ("ct", json!("not base64!")),
        ] {
            let mut e = env();
            e[k] = v;
            assert!(validate(&e, PropertyType::Text).is_err(), "{k}");
        }
    }

    #[test]
    fn the_preview_is_typed_like_the_column() {
        let mut e = env();
        e["preview"] = json!("2031-05-01T00:00:00+02:00");
        assert_eq!(
            validate(&e, PropertyType::Date).unwrap()["preview"],
            "2031-04-30T22:00:00Z"
        );
        e["preview"] = json!("next year");
        assert!(validate(&e, PropertyType::Date).is_err());
        e["preview"] = json!("x".repeat(MAX_PREVIEW_CHARS + 1));
        assert!(validate(&e, PropertyType::Text).is_err());
    }

    #[test]
    fn only_typed_scalars_can_be_protected() {
        assert!(validate(&env(), PropertyType::Relation).is_err());
        assert!(validate(&env(), PropertyType::Boolean).is_err());
    }

    #[test]
    fn redaction_drops_the_ciphertext_and_keeps_the_preview() {
        let mut props =
            json!({ "title": "Passport", "values": { "Number": env(), "Country": "FR" } });
        redact_values(&mut props);
        let cell = &props["values"]["Number"];
        assert!(cell.get("ct").is_none() && cell.get("iv").is_none());
        assert_eq!(cell["preview"], "…4521");
        assert_eq!(props["values"]["Country"], "FR");
        assert_eq!(cleartext(cell), Some(&json!("…4521")));
    }
}
