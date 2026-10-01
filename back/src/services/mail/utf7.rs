//! IMAP folder names travel in "modified UTF-7" (RFC 3501 §5.1.3):
//! `Envoyés` is `Envoy&AOk-s` on the wire. Only decoding is needed (to
//! recognise a sent folder by name); commands always reuse the name the
//! server sent, byte for byte.

use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD as B64;

/// Decode a folder name. Anything malformed is kept as sent.
pub(crate) fn decode(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut rest = name;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('-') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let encoded = &after[..end];
        if encoded.is_empty() {
            out.push('&');
        } else {
            match decode_chunk(encoded) {
                Some(s) => out.push_str(&s),
                None => out.push_str(&rest[start..start + 1 + end + 1]),
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

fn decode_chunk(encoded: &str) -> Option<String> {
    let bytes = B64.decode(encoded.replace(',', "/")).ok()?;
    if bytes.len() % 2 != 0 {
        return None;
    }
    let units: Vec<u16> = bytes
        .chunks(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16(&units).ok()
}

#[cfg(test)]
mod tests {
    use super::decode;

    #[test]
    fn decodes_localised_folder_names() {
        assert_eq!(decode("Envoy&AOk-s"), "Envoyés");
        assert_eq!(
            decode("[Gmail]/Messages envoy&AOk-s"),
            "[Gmail]/Messages envoyés"
        );
        assert_eq!(decode("&AMk-l&AOk-ments envoy&AOk-s"), "Éléments envoyés");
        assert_eq!(decode("Tom &- Jerry"), "Tom & Jerry");
        assert_eq!(decode("Sent"), "Sent");
        // Malformed input is kept, never a panic.
        assert_eq!(decode("Broken &AOk"), "Broken &AOk");
        assert_eq!(decode("Odd &A-"), "Odd &A-");
    }
}
