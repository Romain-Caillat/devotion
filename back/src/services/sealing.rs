//! Server-held secrets at rest: AES-256-GCM under a key derived (HKDF-
//! SHA256) from `DEVOTION_TOKEN_HMAC_KEY`, the one server secret every
//! backup archive already carries — a restore on another machine opens
//! them again. Used for model providers' API keys
//! (intelligence/configure-models) and mailbox app passwords
//! (capture/sync-mailboxes).
//!
//! Each use derives its own key (`SealPurpose`, a distinct HKDF info):
//! a provider key's ciphertext pasted into a mailbox row does not open,
//! and the reverse. The row id is the associated data: a sealed value
//! copied onto another row does not open either.
//!
//! The per-process random HMAC fallback is never used here: a value
//! sealed under it would be unreadable after the next restart. Without
//! a configured HMAC key the server refuses to store a secret.
//!
//! Sealed form: `v1.<nonce, base64>.<ciphertext + tag, base64>`.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD as B64;
use hkdf::Hkdf;
use rand::RngCore;
use sha2::Sha256;

const VERSION: &str = "v1";

/// What a sealing key is for. The info strings are stored state: a
/// changed string makes every value sealed under it unreadable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealPurpose {
    LlmProviderKey,
    MailboxPassword,
    /// capture/send-mails — a mailbox's sending password, when it is not
    /// the reading one.
    MailboxSmtpPassword,
    /// plugins/declare-capabilities — what Devotion shows a plugin.
    PluginToken,
}

impl SealPurpose {
    fn info(self) -> &'static [u8] {
        match self {
            Self::LlmProviderKey => b"devotion/llm-provider-key/v1",
            Self::MailboxPassword => b"devotion/mailbox-password/v1",
            Self::MailboxSmtpPassword => b"devotion/mailbox-smtp-password/v1",
            Self::PluginToken => b"devotion/plugin-token/v1",
        }
    }
}

#[derive(Clone)]
pub struct SealingKey([u8; 32]);

impl std::fmt::Debug for SealingKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SealingKey(..)")
    }
}

impl SealingKey {
    /// Derive the sealing key for `purpose` from the server's HMAC key.
    pub fn derive(hmac_key: &[u8], purpose: SealPurpose) -> Self {
        let hk = Hkdf::<Sha256>::new(None, hmac_key);
        let mut out = [0u8; 32];
        hk.expand(purpose.info(), &mut out)
            .expect("32 bytes is a valid HKDF-SHA256 length");
        SealingKey(out)
    }

    pub fn seal(&self, aad: &[u8], plaintext: &str) -> String {
        let cipher = Aes256Gcm::new_from_slice(&self.0).expect("32-byte key");
        let mut nonce = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce);
        let ct = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: plaintext.as_bytes(),
                    aad,
                },
            )
            .expect("AES-GCM encryption does not fail on in-memory input");
        format!("{VERSION}.{}.{}", B64.encode(nonce), B64.encode(ct))
    }

    /// `None` when the value was sealed under another key or purpose,
    /// for another row, or is not a sealed value at all.
    pub fn open(&self, aad: &[u8], sealed: &str) -> Option<String> {
        let mut parts = sealed.split('.');
        if parts.next()? != VERSION {
            return None;
        }
        let nonce = B64.decode(parts.next()?).ok()?;
        let ct = B64.decode(parts.next()?).ok()?;
        if nonce.len() != 12 || parts.next().is_some() {
            return None;
        }
        let cipher = Aes256Gcm::new_from_slice(&self.0).ok()?;
        let clear = cipher
            .decrypt(Nonce::from_slice(&nonce), Payload { msg: &ct, aad })
            .ok()?;
        String::from_utf8(clear).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sealed_value_opens_only_with_the_same_secret_and_row() {
        let key = SealingKey::derive(&[7u8; 32], SealPurpose::LlmProviderKey);
        let sealed = key.seal(b"row-1", "sk-live-abcdef");
        assert!(!sealed.contains("sk-live"));
        assert_eq!(
            key.open(b"row-1", &sealed).as_deref(),
            Some("sk-live-abcdef")
        );
        assert_eq!(key.open(b"row-2", &sealed), None);
        assert_eq!(
            SealingKey::derive(&[8u8; 32], SealPurpose::LlmProviderKey).open(b"row-1", &sealed),
            None
        );
        // Two seals of one value differ (fresh nonce).
        assert_ne!(sealed, key.seal(b"row-1", "sk-live-abcdef"));
    }

    #[test]
    fn a_provider_key_sealed_before_mailboxes_existed_still_opens() {
        // Sealed by the former `llm::secret::SecretKey` (same HMAC key,
        // same row): moving the code must not lock owners out of their
        // stored provider keys.
        let sealed = "v1.311SLAykElyF4ZZW.BWO2Ttpj57ffL3z24d7tP3pfQc/XKRleYN45koGrPk6ivZg";
        let key = SealingKey::derive(&[42u8; 32], SealPurpose::LlmProviderKey);
        assert_eq!(
            key.open(b"provider-row", sealed).as_deref(),
            Some("sk-before-the-split")
        );
    }

    #[test]
    fn each_purpose_has_its_own_key() {
        let hmac = [9u8; 32];
        let llm = SealingKey::derive(&hmac, SealPurpose::LlmProviderKey);
        let mail = SealingKey::derive(&hmac, SealPurpose::MailboxPassword);
        let sealed = llm.seal(b"row", "secret");
        assert_eq!(mail.open(b"row", &sealed), None);
        let sealed = mail.seal(b"row", "app-password");
        assert_eq!(llm.open(b"row", &sealed), None);
        assert_eq!(mail.open(b"row", &sealed).as_deref(), Some("app-password"));
    }
}
