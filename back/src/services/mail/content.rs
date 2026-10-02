//! What is kept of a message: who, to whom, subject, date, its text and
//! the names of its attachments.
//!
//! - The text is the `text/plain` part, or else the HTML part reduced to
//!   text (no markup, no image, no remote content is ever stored for
//!   display). Character sets are decoded (mail-parser, full encodings).
//!   Invisible padding and runs of blank lines are dropped.
//! - The text is computed once, at copy time; the message itself is not
//!   kept. A change to this reduction reaches mails already copied only
//!   through a new copy (a migration that sets every folder's `last_uid`
//!   back to 0: the copy rewrites each mail in place, see
//!   `db::mailboxes::store_batch`).
//! - The text is capped (`text_truncated`); attachments are listed by
//!   name, size and type only, their content is never read.
//! - Every string is cleared of NUL characters (PostgreSQL text refuses
//!   them: one such mail would otherwise block its folder for good) and
//!   capped in length.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use chrono::{DateTime, TimeZone, Utc};
use mail_parser::decoders::html::html_to_text;
use mail_parser::{Address, Message, MessageParser, MimeHeaders, PartType};
use regex::Regex;
use serde_json::{Value, json};

use super::html;
use super::imap::Part;
use crate::db::mailboxes::NewMail;

/// Characters of text kept per mail.
pub(crate) const MAX_TEXT_CHARS: usize = 100_000;
/// Bytes read of the text part of a message too large to fetch whole.
/// Beyond this the text is cut, and the mail is marked truncated.
pub(crate) const TEXT_PART_MAX: u32 = 256 * 1024;
/// Bytes read of the HTML part of a message too large to fetch whole.
pub(crate) const HTML_PART_MAX: u32 = 512 * 1024;
const SNIPPET_CHARS: usize = 200;
const MAX_SUBJECT_CHARS: usize = 998;
const MAX_NAME_CHARS: usize = 300;
const MAX_ADDRESS_CHARS: usize = 320;
const MAX_RECIPIENTS: usize = 200;
const MAX_ATTACHMENTS: usize = 100;

fn clean(s: &str, max_chars: usize) -> String {
    s.chars().filter(|c| *c != '\0').take(max_chars).collect()
}

fn clean_opt(s: Option<&str>, max_chars: usize) -> Option<String> {
    s.map(|s| clean(s.trim(), max_chars))
        .filter(|s| !s.is_empty())
}

fn people(addr: Option<&Address<'_>>) -> Vec<(Option<String>, String)> {
    let Some(addr) = addr else {
        return Vec::new();
    };
    addr.iter()
        .filter_map(|a| {
            let address = clean_opt(a.address(), MAX_ADDRESS_CHARS)?;
            Some((clean_opt(a.name(), MAX_NAME_CHARS), address))
        })
        .take(MAX_RECIPIENTS)
        .collect()
}

fn people_json(list: &[(Option<String>, String)]) -> Value {
    Value::Array(
        list.iter()
            .map(|(name, address)| json!({ "name": name, "address": address }))
            .collect(),
    )
}

// mail-parser skips `<head>`, `<style>` and `<script>`, and breaks a line
// at `<br>`, only when the tag carries no attribute: a newsletter's
// `<style type="text/css">` in the body put its CSS at the top of the
// text, and `<br class="…">` broke no line. Drop those elements whatever
// their attributes, and strip the attributes of `<br>`.
static HIDDEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?is)<head\b[^>]*>.*?</head\s*>|<style\b[^>]*>.*?</style\s*>|<script\b[^>]*>.*?</script\s*>|<title\b[^>]*>.*?</title\s*>|<template\b[^>]*>.*?</template\s*>",
    )
    .expect("static regex")
});
static BREAK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<br\b[^>]*>").expect("static regex"));
// mail-parser also breaks lines only at `<br>` and `</p>`: a heading, a
// list item or a table row runs into what follows ("Cette semaineLe
// marché…"). End those blocks with a line break before the reduction.
static BLOCK_END: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)</(?:h[1-6]|div|li|tr|table|ul|ol|blockquote|section|article|header|footer|dt|dd)\s*>",
    )
    .expect("static regex")
});
// Table cells end with a space. A plain space after the tag is lost when
// the cell starts a line ("Voiture 12Place 45"); a character reference is
// always written out.
static CELL_END: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)</t[dh]\s*>").expect("static regex"));

/// Characters that show nothing. Newsletters pad their preview text with
/// hundreds of them so that a mail client's preview stops there; kept,
/// they made long blank runs in the text and the list's snippet. The zero
/// width joiner stays: it holds emoji sequences together.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{200b}' | '\u{200c}' | '\u{2060}' | '\u{feff}' | '\u{034f}' | '\u{00ad}' | '\u{180e}'
    )
}

/// One blank line at most between two lines of text, and no line that
/// only holds spaces (non-breaking ones included). Text reduced from HTML
/// also loses its indentation and its runs of spaces, which come from the
/// markup's layout; a plain text part keeps both (quotes, aligned tables).
fn tidy(text: &str, from_html: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut gap = false;
    for line in text.lines() {
        let line: String = line.chars().filter(|c| !is_invisible(*c)).collect();
        let line = if from_html {
            line.trim()
        } else {
            line.trim_end()
        };
        if line.is_empty() {
            gap = !out.is_empty();
            continue;
        }
        if !out.is_empty() {
            out.push_str(if gap { "\n\n" } else { "\n" });
        }
        gap = false;
        if from_html {
            let mut last_space = false;
            for c in line.chars() {
                let space = c == ' ' || c == '\t';
                if !(space && last_space) {
                    out.push(if space { ' ' } else { c });
                }
                last_space = space;
            }
        } else {
            out.push_str(line);
        }
    }
    out
}

/// The text of a message's first text body, HTML reduced to text.
fn body_text(msg: &Message) -> String {
    let Some(part) = msg.text_part(0) else {
        return String::new();
    };
    match &part.body {
        PartType::Text(text) => tidy(text, false),
        PartType::Html(html) => {
            let html = HIDDEN.replace_all(html, "");
            let html = BREAK.replace_all(&html, "<br>");
            let html = BLOCK_END.replace_all(&html, "$0<br>");
            let html = CELL_END.replace_all(&html, "$0&#32;");
            tidy(&html_to_text(&html), true)
        }
        _ => String::new(),
    }
}

/// Normalised text and whether it was cut.
fn finish_text(text: &str) -> (String, bool) {
    let text = text.replace("\r\n", "\n").replace('\0', "");
    let text = text.trim();
    let mut out = String::with_capacity(text.len().min(MAX_TEXT_CHARS * 4));
    let mut truncated = false;
    for (i, c) in text.chars().enumerate() {
        if i == MAX_TEXT_CHARS {
            truncated = true;
            break;
        }
        out.push(c);
    }
    (out, truncated)
}

pub(crate) fn snippet(text: &str) -> String {
    let mut out = String::new();
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
        if out.chars().count() >= SNIPPET_CHARS {
            break;
        }
    }
    out.chars().take(SNIPPET_CHARS).collect()
}

/// The Date header as a UTC instant, when it is one at all. An
/// out-of-range date (a broken clock or decoder: month 13, hour 25…) is
/// dropped, so the mail falls back to its arrival date instead of landing
/// at a nonsensical instant.
fn header_date(msg: &mail_parser::Message<'_>) -> Option<DateTime<Utc>> {
    let d = msg.date()?;
    if !d.is_valid() {
        return None;
    }
    Utc.timestamp_opt(d.to_timestamp(), 0).single()
}

/// The newest-first key: the Date header unless it is more than a day
/// past the arrival (a wrong clock, a spam trick), else the arrival
/// date. The UID goes in the microseconds so that two mails of one
/// second still have distinct keys for paging.
fn sort_key(
    header: Option<DateTime<Utc>>,
    internal: Option<DateTime<Utc>>,
    uid: u32,
) -> DateTime<Utc> {
    let base = match (header, internal) {
        (Some(h), Some(i)) if h <= i + chrono::Duration::days(1) => h,
        (_, Some(i)) => i,
        (Some(h), None) => h,
        (None, None) => Utc::now(),
    };
    let second = Utc
        .timestamp_opt(base.timestamp(), 0)
        .single()
        .unwrap_or(base);
    second + chrono::Duration::microseconds(i64::from(uid % 1_000_000))
}

/// A part kept by name: an attachment, or an image the HTML embeds. Its
/// IMAP section and transfer encoding let the server read it from the
/// mailbox when the person opens it; nothing of its content is stored.
struct Attachment {
    name: Option<String>,
    size: Option<i64>,
    mime: Option<String>,
    /// IMAP section path, numbered like `imap::flatten`.
    part: Vec<u32>,
    encoding: String,
    cid: Option<String>,
}

/// `inline`: an image the HTML shows in place, not an attachment (no
/// paperclip, not in the attachments list).
fn attachments_json(list: &[Attachment], shown_inline: &HashSet<String>) -> Value {
    Value::Array(
        list.iter()
            .take(MAX_ATTACHMENTS)
            .map(|a| {
                let part: Vec<String> = a.part.iter().map(u32::to_string).collect();
                json!({
                    "name": a.name,
                    "size": a.size,
                    "mime": a.mime,
                    "part": part.join("."),
                    "enc": a.encoding,
                    "cid": a.cid,
                    "inline": a.cid.as_ref().is_some_and(|c| shown_inline.contains(c)),
                })
            })
            .collect(),
    )
}

/// The HTML part, raw, and whether only its start was read.
pub(crate) struct RawHtml {
    pub html: String,
    pub cut: bool,
}

fn assemble(
    msg: Option<&mail_parser::Message<'_>>,
    uid: u32,
    internal: Option<DateTime<Utc>>,
    text: &str,
    cut_before_decode: bool,
    html: Option<RawHtml>,
    attachments: &[Attachment],
) -> NewMail {
    let (layout, html_cut) = match html {
        Some(raw) => (html::clean(&raw.html), raw.cut),
        None => (None, false),
    };
    let shown_inline = layout.as_ref().map(|l| l.cids.clone()).unwrap_or_default();
    let from = people(msg.and_then(|m| m.from()));
    let (from_name, from_address) = match from.into_iter().next() {
        Some((name, address)) => (name, Some(address)),
        None => (None, None),
    };
    let header = msg.and_then(header_date);
    let (body_text, char_capped) = finish_text(text);
    // Truncated if the stored text hit the character cap, or if the fetch
    // itself only read the first bytes of a large text part.
    let text_truncated = char_capped || cut_before_decode;
    NewMail {
        uid: i64::from(uid),
        message_id: clean_opt(msg.and_then(|m| m.message_id()), MAX_SUBJECT_CHARS),
        from_name,
        from_address,
        to: people_json(&people(msg.and_then(|m| m.to()))),
        cc: people_json(&people(msg.and_then(|m| m.cc()))),
        subject: clean_opt(msg.and_then(|m| m.subject()), MAX_SUBJECT_CHARS),
        sent_at: header.or(internal),
        sort_at: sort_key(header, internal, uid),
        snippet: snippet(&body_text),
        body_text,
        text_truncated,
        html_truncated: layout.is_some() && html_cut,
        remote_images: Value::Array(
            layout
                .as_ref()
                .map(|l| l.remote.iter().cloned().map(Value::String).collect())
                .unwrap_or_default(),
        ),
        body_html: layout.map(|l| l.html),
        attachments: attachments_json(attachments, &shown_inline),
        // Set by the copy from the message's flags.
        seen: false,
    }
}

/// The IMAP section path of every part of a parsed message, numbered as
/// `imap::flatten` numbers a BODYSTRUCTURE: a single-part message is 1,
/// the children of a multipart its number plus `.1`, `.2`…; an attached
/// message is one leaf.
fn part_paths(msg: &Message<'_>) -> HashMap<u32, Vec<u32>> {
    let mut out = HashMap::new();
    let mut stack: Vec<(u32, Vec<u32>)> = vec![(0, Vec::new())];
    while let Some((id, prefix)) = stack.pop() {
        let Some(part) = msg.parts.get(id as usize) else {
            continue;
        };
        match &part.body {
            PartType::Multipart(children) => {
                for (i, child) in children.iter().enumerate() {
                    let mut path = prefix.clone();
                    path.push(i as u32 + 1);
                    stack.push((*child, path));
                }
            }
            _ => {
                out.insert(id, if prefix.is_empty() { vec![1] } else { prefix });
            }
        }
    }
    out
}

/// A whole message (small enough to have been fetched at once).
pub(crate) fn from_full(raw: &[u8], uid: u32, internal: Option<DateTime<Utc>>) -> NewMail {
    let parser = MessageParser::default();
    let Some(msg) = parser.parse(raw) else {
        return assemble(None, uid, internal, "", false, None, &[]);
    };
    let text = body_text(&msg);
    let html = msg.html_part(0).and_then(|p| match &p.body {
        PartType::Html(h) => Some(RawHtml {
            html: h.to_string(),
            cut: false,
        }),
        _ => None,
    });
    let paths = part_paths(&msg);
    let attachments: Vec<Attachment> = msg
        .attachments
        .iter()
        .filter_map(|id| Some((msg.parts.get(*id as usize)?, paths.get(id)?)))
        .filter(|(p, _)| {
            p.attachment_name().is_some()
                || p.content_id().is_some()
                || p.content_disposition()
                    .is_some_and(|d| d.c_type.eq_ignore_ascii_case("attachment"))
        })
        .map(|(p, path)| Attachment {
            name: clean_opt(p.attachment_name(), MAX_NAME_CHARS),
            size: Some(p.len() as i64),
            mime: p.content_type().map(|ct| {
                clean(
                    &match ct.subtype() {
                        Some(sub) => format!("{}/{}", ct.ctype(), sub),
                        None => ct.ctype().to_string(),
                    }
                    .to_ascii_lowercase(),
                    MAX_NAME_CHARS,
                )
            }),
            part: path.clone(),
            encoding: p
                .content_transfer_encoding()
                .map(|e| e.trim().to_ascii_lowercase())
                .unwrap_or_else(|| "7bit".to_string()),
            cid: p
                .content_id()
                .map(html::normalize_cid)
                .filter(|c| !c.is_empty()),
        })
        .collect();
    assemble(Some(&msg), uid, internal, &text, false, html, &attachments)
}

/// The decoded size of a part from the encoded octets BODYSTRUCTURE
/// reports: base64 carries about a third more than it decodes to; other
/// encodings keep their size. Close, not exact (base64 counts its line
/// breaks), but no longer a third too large.
fn decoded_size(encoding: &str, octets: u32) -> i64 {
    if encoding.eq_ignore_ascii_case("base64") {
        i64::from(octets) * 3 / 4
    } else {
        i64::from(octets)
    }
}

/// The HTML part to read from a BODYSTRUCTURE, for the layout.
pub(crate) fn html_part(parts: &[Part]) -> Option<&Part> {
    parts
        .iter()
        .find(|p| p.mime == "text/html" && !p.attachment && p.name.is_none())
}

/// The text part to read from a BODYSTRUCTURE: the first plain text
/// that is not an attachment, else the first such HTML.
pub(crate) fn text_part(parts: &[Part]) -> Option<&Part> {
    let body = |mime: &str| {
        parts
            .iter()
            .find(|p| p.mime == mime && !p.attachment && p.name.is_none())
    };
    body("text/plain").or_else(|| body("text/html"))
}

/// A large message: its header, the start of its text part and of its
/// HTML part (still transfer-encoded) and its MIME tree.
pub(crate) fn from_parts(
    header: &[u8],
    text: Option<(&Part, &[u8])>,
    html: Option<(&Part, &[u8])>,
    parts: &[Part],
    uid: u32,
    internal: Option<DateTime<Utc>>,
) -> NewMail {
    let parser = MessageParser::default();
    let msg = parser.parse_headers(header);
    let decoded = text
        .map(|(part, bytes)| decode_part(part, bytes))
        .unwrap_or_default();
    // Only the first bytes of a large text part are read, so its text is
    // cut even when, reduced from HTML, it stays under the character cap.
    let cut_before_decode = text.is_some_and(|(part, _)| part.size > TEXT_PART_MAX);
    let html = html.map(|(part, bytes)| RawHtml {
        html: decode_html(part, bytes, HTML_PART_MAX),
        cut: part.size > HTML_PART_MAX,
    });
    let attachments: Vec<Attachment> = parts
        .iter()
        .filter(|p| {
            p.attachment || p.name.is_some() || (p.cid.is_some() && !p.mime.starts_with("text/"))
        })
        .map(|p| Attachment {
            name: clean_opt(p.name.as_deref(), MAX_NAME_CHARS),
            size: Some(decoded_size(&p.encoding, p.size)),
            mime: Some(clean(&p.mime, MAX_NAME_CHARS)),
            part: p.path.clone(),
            encoding: p.encoding.clone(),
            cid: p.cid.clone(),
        })
        .collect();
    assemble(
        msg.as_ref(),
        uid,
        internal,
        &decoded,
        cut_before_decode,
        html,
        &attachments,
    )
}

/// The start of a large HTML part, decoded to a string (no reduction).
fn decode_html(part: &Part, bytes: &[u8], read_max: u32) -> String {
    let entity = part_entity(part, bytes, read_max);
    MessageParser::default()
        .parse(&entity)
        .and_then(|m| match m.html_part(0).map(|p| &p.body) {
            Some(PartType::Html(h)) => Some(h.to_string()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Decode one part's bytes by wrapping them in a minimal MIME entity,
/// so mail-parser applies its transfer and charset decoders (and its
/// HTML-to-text reduction).
fn decode_part(part: &Part, bytes: &[u8]) -> String {
    let entity = part_entity(part, bytes, TEXT_PART_MAX);
    MessageParser::default()
        .parse(&entity)
        .map(|m| body_text(&m))
        .unwrap_or_default()
}

/// A minimal MIME entity around one text part's bytes; `read_max` is how
/// much of the part was read.
fn part_entity(part: &Part, bytes: &[u8], read_max: u32) -> Vec<u8> {
    let charset = part
        .charset
        .as_deref()
        .filter(|c| {
            c.chars()
                .all(|ch| ch.is_ascii_alphanumeric() || "-_.:".contains(ch))
        })
        .unwrap_or("us-ascii");
    let encoding = if part
        .encoding
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
    {
        part.encoding.as_str()
    } else {
        "8bit"
    };
    let mime = if part.mime == "text/html" {
        "text/html"
    } else {
        "text/plain"
    };
    // A base64 part read only in part may end mid-quantum, which decodes
    // to nothing useful; drop the trailing incomplete line so whole
    // quanta remain.
    let bytes = if encoding.eq_ignore_ascii_case("base64") && part.size > read_max {
        match bytes.iter().rposition(|b| *b == b'\n') {
            Some(nl) => &bytes[..=nl],
            None => &bytes[..bytes.len() - bytes.len() % 4],
        }
    } else {
        bytes
    };
    let mut entity = format!(
        "Content-Type: {mime}; charset=\"{charset}\"\r\nContent-Transfer-Encoding: {encoding}\r\n\r\n"
    )
    .into_bytes();
    entity.extend_from_slice(bytes);
    entity
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_mail_keeps_people_subject_and_text() {
        let raw = b"From: \"Alice Martin\" <alice@example.org>\r\n\
To: Bob <bob@example.org>, carol@example.org\r\n\
Cc: dave@example.org\r\n\
Subject: =?UTF-8?Q?Facture_d=C3=A9cembre?=\r\n\
Date: Tue, 01 Sep 2026 10:00:00 +0200\r\n\
Message-ID: <abc@example.org>\r\n\
Content-Type: text/plain; charset=iso-8859-1\r\n\
Content-Transfer-Encoding: quoted-printable\r\n\r\n\
Voici la facture de d=E9cembre.\r\n";
        let m = from_full(raw, 7, None);
        assert_eq!(m.from_name.as_deref(), Some("Alice Martin"));
        assert_eq!(m.from_address.as_deref(), Some("alice@example.org"));
        assert_eq!(m.subject.as_deref(), Some("Facture décembre"));
        assert_eq!(m.body_text, "Voici la facture de décembre.");
        assert_eq!(m.to.as_array().unwrap().len(), 2);
        assert_eq!(m.to[0]["name"], "Bob");
        assert_eq!(m.cc[0]["address"], "dave@example.org");
        assert_eq!(m.message_id.as_deref(), Some("abc@example.org"));
        assert_eq!(m.sent_at.unwrap().to_rfc3339(), "2026-09-01T08:00:00+00:00");
        assert!(!m.text_truncated);
    }

    #[test]
    fn html_only_mail_is_reduced_to_text_and_attachments_are_named_only() {
        let raw = b"From: shop@example.org\r\nSubject: Order\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"b1\"\r\n\r\n\
--b1\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
<html><head><style>p{color:red}</style><script>track()</script></head>\
<body><p>Thank <b>you</b></p><img src=\"https://tracker.example/p.gif\"></body></html>\r\n\
--b1\r\nContent-Type: application/pdf; name=\"invoice.pdf\"\r\n\
Content-Disposition: attachment; filename=\"invoice.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\r\nJVBERi0xLjQK\r\n--b1--\r\n";
        let m = from_full(raw, 1, None);
        assert!(m.body_text.contains("Thank you"), "{}", m.body_text);
        assert!(!m.body_text.contains('<'));
        assert!(!m.body_text.contains("color:red") && !m.body_text.contains("track()"));
        assert!(!m.body_text.contains("tracker.example"));
        let att = m.attachments.as_array().unwrap();
        assert_eq!(att.len(), 1);
        assert_eq!(att[0]["name"], "invoice.pdf");
        assert_eq!(att[0]["mime"], "application/pdf");
        assert_eq!(att[0]["size"], 9);
    }

    #[test]
    fn html_blocks_and_cells_do_not_run_into_each_other() {
        let raw = "Subject: News\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
<h1>Cette semaine</h1><p>Le march&eacute; ouvre.</p>\
<table><tr><td>Total</td><td>84,20</td></tr></table>\
<div><ul><li>un</li><li>deux</li></ul></div><div>fin</div>\r\n";
        let m = from_full(raw.as_bytes(), 1, None);
        let t = &m.body_text;
        assert!(t.contains("Cette semaine\nLe marché ouvre."), "{t}");
        assert!(t.contains("Total 84,20"), "{t}");
        assert!(t.contains("un\ndeux"), "{t}");
        assert!(!t.contains("\n\n\n"), "{t}");
        assert!(t.ends_with("fin"), "{t}");
    }

    #[test]
    fn styles_with_attributes_never_reach_the_text_or_the_snippet() {
        let raw = "Subject: La matinale\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
<html><head lang=\"fr\"><title>La matinale</title><style type=\"text/css\">body{margin:0}</style></head>\
<body><style type=\"text/css\">@media only screen and (max-width:600px){.col{width:100%!important}}</style>\
<script type=\"text/javascript\">track()</script>\
<p>Bonjour,</p></body></html>\r\n";
        let m = from_full(raw.as_bytes(), 1, None);
        assert_eq!(m.body_text, "Bonjour,");
        assert_eq!(m.snippet, "Bonjour,");
    }

    #[test]
    fn preview_padding_and_blank_layout_lines_are_dropped() {
        let padding = "&zwnj;&nbsp;&#847;&shy;&#8203;".repeat(80);
        let raw = format!(
            "Subject: News\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
<div style=\"display:none\">L'essentiel du jour {padding}</div>\
<table><tr><td height=\"20\">&nbsp;</td></tr>\
<tr><td>\n   <h1>Bonjour,</h1>\n   <p>Voici   la suite.<br class=\"hide\">Fin de ligne</p></td></tr>\
<tr><td>&nbsp;</td></tr><tr><td>&nbsp;</td></tr>\
<tr><td>Se d&eacute;sinscrire</td></tr></table>\r\n"
        );
        let m = from_full(raw.as_bytes(), 1, None);
        assert_eq!(
            m.body_text,
            "L'essentiel du jour\n\nBonjour,\nVoici la suite.\nFin de ligne\n\nSe désinscrire"
        );
        assert!(
            m.snippet.starts_with("L'essentiel du jour Bonjour,"),
            "{}",
            m.snippet
        );
    }

    #[test]
    fn a_cell_starting_a_line_is_still_spaced_from_the_next() {
        let raw = "Subject: Voyage\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
<table><tr><td>D&eacute;part</td><td></td><td>Arriv&eacute;e</td></tr>\n\
<tr><td>Voiture</td><td>12</td><td>Place 45</td></tr></table>\r\n";
        let m = from_full(raw.as_bytes(), 1, None);
        assert_eq!(m.body_text, "Départ Arrivée\nVoiture 12 Place 45");
    }

    #[test]
    fn a_plain_text_part_keeps_its_indentation_and_loses_its_padding() {
        let raw = "Subject: Re: dossier\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n\
Merci \u{200c}\u{200c}\u{200c}\r\n\r\n\r\n\r\n\u{a0}\r\n  > le dossier est complet   \r\n\
Total   84,20\r\nBonne soir\u{e9}e \u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\r\n";
        let m = from_full(raw.as_bytes(), 1, None);
        assert_eq!(
            m.body_text,
            "Merci\n\n  > le dossier est complet\nTotal   84,20\nBonne soirée \u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}"
        );
    }

    #[test]
    fn long_text_is_capped_and_nul_characters_dropped() {
        let mut raw = b"Subject: big\0one\r\nContent-Type: text/plain\r\n\r\n".to_vec();
        raw.extend(std::iter::repeat_n(b'a', MAX_TEXT_CHARS + 50));
        let m = from_full(&raw, 1, None);
        assert!(m.text_truncated);
        assert_eq!(m.body_text.chars().count(), MAX_TEXT_CHARS);
        assert_eq!(m.subject.as_deref(), Some("bigone"));
        assert_eq!(m.snippet.chars().count(), 200);
    }

    #[test]
    fn a_large_message_part_is_decoded_from_its_structure() {
        let header = b"From: a@example.org\r\nSubject: Scan\r\n\r\n";
        let text = Part {
            path: vec![1],
            mime: "text/plain".into(),
            charset: Some("windows-1252".into()),
            encoding: "base64".into(),
            size: 12,
            name: None,
            attachment: false,
            cid: None,
        };
        let scan = Part {
            path: vec![2],
            mime: "image/jpeg".into(),
            charset: None,
            encoding: "base64".into(),
            size: 4_000_000,
            name: Some("scan.jpg".into()),
            attachment: true,
            cid: None,
        };
        let parts = vec![text.clone(), scan];
        assert_eq!(text_part(&parts), Some(&text));
        // "Ci-joint é" in windows-1252, base64.
        let m = from_parts(
            header,
            Some((&text, b"Q2ktam9pbnQg6Q==")),
            None,
            &parts,
            3,
            None,
        );
        assert_eq!(m.body_text, "Ci-joint é");
        assert_eq!(m.subject.as_deref(), Some("Scan"));
        assert_eq!(m.attachments[0]["name"], "scan.jpg");
        // The decoded size, not the ~third-larger base64 size on the wire.
        assert_eq!(m.attachments[0]["size"], 3_000_000);
        assert!(!m.text_truncated);
    }

    #[test]
    fn a_large_text_part_read_only_in_part_is_marked_truncated() {
        let header = b"From: a@example.org\r\nSubject: Long\r\n\r\n";
        // A text part larger than what the fetch reads: even a short
        // decoded result must be flagged as cut.
        let text = Part {
            path: vec![1],
            mime: "text/html".into(),
            charset: Some("utf-8".into()),
            encoding: "7bit".into(),
            size: TEXT_PART_MAX + 1,
            name: None,
            attachment: false,
            cid: None,
        };
        let parts = vec![text.clone()];
        let m = from_parts(
            header,
            Some((&text, b"<p>hello</p>")),
            None,
            &parts,
            1,
            None,
        );
        assert!(m.body_text.contains("hello"));
        assert!(m.text_truncated);
    }

    #[test]
    fn an_out_of_range_date_header_falls_back_to_the_arrival_date() {
        let internal = Utc.with_ymd_and_hms(2026, 9, 1, 8, 0, 0).unwrap();
        // An hour of 25 is structurally a date but out of range.
        let raw = b"From: a@example.org\r\nSubject: Scan\r\n\
Date: Wed, 01 Jan 2026 25:00:00 +0000\r\n\
Content-Type: text/plain\r\n\r\nhi\r\n";
        let m = from_full(raw, 1, Some(internal));
        assert_eq!(m.sent_at, Some(internal));
        assert_eq!(m.sort_at.timestamp(), internal.timestamp());
    }

    #[test]
    fn sort_key_prefers_a_plausible_date_header_and_separates_one_second() {
        let i = Utc.with_ymd_and_hms(2026, 9, 1, 10, 0, 0).unwrap();
        let h = Utc.with_ymd_and_hms(2026, 9, 1, 9, 59, 0).unwrap();
        assert_eq!(sort_key(Some(h), Some(i), 0), h);
        let future = Utc.with_ymd_and_hms(2030, 1, 1, 0, 0, 0).unwrap();
        assert_eq!(sort_key(Some(future), Some(i), 0), i);
        assert_ne!(sort_key(None, Some(i), 1), sort_key(None, Some(i), 2));
    }
}
