//! Provider API keys at rest: AES-256-GCM under a key derived (HKDF-
//! SHA256) from `DEVOTION_TOKEN_HMAC_KEY`, the one server secret every
//! backup archive already carries — a restore on another machine opens
//! the keys again. The provider id is the associated data: a sealed key
//! copied onto another row does not open.
//!
//! The per-process random HMAC fallback is never used here: a key
//! sealed under it would be unreadable after the next restart. Without
//! a configured HMAC key the server refuses to store an API key
//! (`LLM_SERVER_SECRET_MISSING`); keyless providers (a local Ollama)
//! still work.
//!
//! Sealed form: `v1.<nonce, base64>.<ciphertext + tag, base64>`.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD as B64;
use hkdf::Hkdf;
use rand::RngCore;
use sha2::Sha256;

const INFO: &[u8] = b"devotion/llm-provider-key/v1";
const VERSION: &str = "v1";

#[derive(Clone)]
pub struct SecretKey([u8; 32]);

impl std::fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretKey(..)")
    }
}

impl SecretKey {
    /// Derive the sealing key from the server's HMAC key.
    pub fn derive(hmac_key: &[u8]) -> Self {
        let hk = Hkdf::<Sha256>::new(None, hmac_key);
        let mut out = [0u8; 32];
        hk.expand(INFO, &mut out)
            .expect("32 bytes is a valid HKDF-SHA256 length");
        SecretKey(out)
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

    /// `None` when the value was sealed under another key, for another
    /// row, or is not a sealed value at all.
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
    fn a_sealed_key_opens_only_with_the_same_secret_and_row() {
        let key = SecretKey::derive(&[7u8; 32]);
        let sealed = key.seal(b"row-1", "sk-live-abcdef");
        assert!(!sealed.contains("sk-live"));
        assert_eq!(
            key.open(b"row-1", &sealed).as_deref(),
            Some("sk-live-abcdef")
        );
        assert_eq!(key.open(b"row-2", &sealed), None);
        assert_eq!(SecretKey::derive(&[8u8; 32]).open(b"row-1", &sealed), None);
        // Two seals of one key differ (fresh nonce).
        assert_ne!(sealed, key.seal(b"row-1", "sk-live-abcdef"));
    }
}
