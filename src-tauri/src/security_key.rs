//! access/unlock-in-installed-app — a passkey held by a YubiKey, asked
//! over USB (CTAP2) instead of through the webview, which refuses the
//! server's passkeys on `tauri://localhost`.
//!
//! A thin pipe: the page builds the WebAuthn client data, checks the
//! server's domain and hashes the PRF salts
//! (`front/src/lib/nativeUnlock.ts`). Errors are codes the page translates.

use std::sync::Mutex;

use ctap_hid_fido2::fidokey::{AssertionExtension, GetAssertionArgsBuilder};
use ctap_hid_fido2::{Cfg, FidoKeyHid, FidoKeyHidFactory};

/// Below this many tries left, a typo could lock the person's real key.
const MIN_PIN_TRIES: i32 = 4;

/// One conversation with the USB key at a time.
static USB: Mutex<()> = Mutex::new(());

/// A passkey that may answer, with the one or two salts of its copies.
pub struct Credential {
    pub id: Vec<u8>,
    pub salts: Vec<[u8; 32]>,
}

pub struct Answer {
    pub credential_id: Vec<u8>,
    pub authenticator_data: Vec<u8>,
    pub signature: Vec<u8>,
    pub user_handle: Vec<u8>,
    /// The secret for each salt, in order.
    pub outputs: Vec<[u8; 32]>,
}

/// Which credential answered. A key may leave the id out when only one
/// was asked for.
fn answered<'a>(credentials: &'a [Credential], id: &[u8]) -> Option<&'a Credential> {
    match credentials {
        [only] if id.is_empty() => Some(only),
        _ => credentials.iter().find(|c| c.id == id),
    }
}

fn code_of(error: &impl std::fmt::Display) -> String {
    // The library only gives CTAP status codes as text.
    let text = format!("{error:#}");
    let codes = [
        ("0x2E", "NO_KEY_COPY"),
        ("0x31", "YUBIKEY_PIN_WRONG"),
        ("0x32", "YUBIKEY_PIN_LOCKED"),
        ("0x34", "YUBIKEY_PIN_LOCKED"),
        ("0x35", "YUBIKEY_NO_PIN"),
        ("0x27", "YUBIKEY_NO_ANSWER"),
        ("0x2F", "YUBIKEY_NO_ANSWER"),
        ("0x3A", "YUBIKEY_NO_ANSWER"),
    ];
    match codes.iter().find(|(status, _)| text.contains(status)) {
        Some((_, code)) => (*code).into(),
        None => format!("YUBIKEY_FAILED: {text}"),
    }
}

/// The credential of `credentials` this key holds. No touch: each one has
/// its own salts, so it must be known before the real question.
fn held<'a>(
    device: &FidoKeyHid,
    rp_id: &str,
    credentials: &'a [Credential],
    pin: &str,
) -> Result<&'a Credential, String> {
    let mut args = GetAssertionArgsBuilder::new(rp_id, b"devotion/which-credential")
        .pin(pin)
        .without_up();
    for c in credentials {
        args = args.add_credential_id(&c.id);
    }
    let found = device
        .get_assertion_with_args(&args.build())
        .map_err(|e| code_of(&e))?;
    found
        .first()
        .and_then(|a| answered(credentials, &a.credential_id))
        .ok_or_else(|| "NO_KEY_COPY".into())
}

/// Sign `client_data` with the passkey of `rp_id` held by the plugged-in
/// key, after its PIN and a touch.
pub fn assert(
    rp_id: &str,
    client_data: &[u8],
    credentials: &[Credential],
    pin: &str,
) -> Result<Answer, String> {
    let _one = USB.lock().unwrap_or_else(|e| e.into_inner());
    // An empty list would ask for any passkey of the domain.
    if credentials.is_empty() {
        return Err("NO_KEY_COPY".into());
    }
    let mut cfg = Cfg::init();
    cfg.keep_alive_msg = String::new();
    let device = FidoKeyHidFactory::create(&cfg).map_err(|_| "YUBIKEY_NOT_FOUND".to_string())?;
    if device.get_pin_retries().map_err(|e| code_of(&e))? < MIN_PIN_TRIES {
        return Err("YUBIKEY_PIN_LOCKED".into());
    }
    let credential = held(&device, rp_id, credentials, pin)?;

    let args = GetAssertionArgsBuilder::new(rp_id, client_data)
        .pin(pin)
        .credential_id(&credential.id);
    let args = match credential.salts[..] {
        [] => args,
        [a] => args.extensions(&[AssertionExtension::HmacSecret(Some(a))]),
        [a, b] => args.extensions(&[AssertionExtension::HmacSecret2(Some((a, b)))]),
        _ => return Err("YUBIKEY_FAILED: at most two salts".into()),
    };
    let answer = device
        .get_assertion_with_args(&args.build())
        .map_err(|e| code_of(&e))?
        .into_iter()
        .next()
        .ok_or("YUBIKEY_NO_ANSWER")?;
    if !answer.flags.user_present_result || !answer.flags.user_verified_result {
        return Err("YUBIKEY_FAILED: no PIN or touch check".into());
    }
    let outputs = answer
        .extensions
        .iter()
        .find_map(|e| match e {
            AssertionExtension::HmacSecret(Some(a)) => Some(vec![*a]),
            AssertionExtension::HmacSecret2(Some((a, b))) => Some(vec![*a, *b]),
            _ => None,
        })
        .unwrap_or_default();
    Ok(Answer {
        credential_id: credential.id.clone(),
        authenticator_data: answer.auth_data,
        signature: answer.signature,
        user_handle: answer.user.id,
        outputs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn credential(id: u8) -> Credential {
        Credential {
            id: vec![id],
            salts: vec![],
        }
    }

    #[test]
    fn finds_the_credential_that_answered() {
        let two = [credential(1), credential(2)];
        assert_eq!(answered(&two, &[2]).unwrap().id, [2]);
        assert!(answered(&two, &[3]).is_none());
        assert!(answered(&two, &[]).is_none(), "ambiguous: never guess");
        assert_eq!(answered(&two[..1], &[]).unwrap().id, [1]);
    }

    #[test]
    fn says_why_by_code() {
        assert_eq!(
            code_of(&"0x2E CTAP2_ERR_NO_CREDENTIALS    No valid credentials provided."),
            "NO_KEY_COPY"
        );
        assert_eq!(
            code_of(&"0x31 CTAP2_ERR_PIN_INVALID   PIN Invalid."),
            "YUBIKEY_PIN_WRONG"
        );
        assert_eq!(code_of(&"read error"), "YUBIKEY_FAILED: read error");
    }

    #[test]
    fn asks_nothing_without_a_credential() {
        assert_eq!(
            assert("example.org", b"{}", &[], "1234").err().unwrap(),
            "NO_KEY_COPY"
        );
    }
}
