//! A strictly read-only IMAP session, and the one session that files a
//! sent mail.
//!
//! The only commands `ReadOnlySession` can send are LOGIN, LIST,
//! EXAMINE, UID SEARCH, UID FETCH and LOGOUT:
//! - EXAMINE, never SELECT: the folder is opened read-only, so the
//!   server itself refuses any change (RFC 3501 §6.3.2);
//! - every FETCH reads with `BODY.PEEK[…]`, `RFC822.SIZE`,
//!   `INTERNALDATE` or `BODYSTRUCTURE`, none of which sets `\Seen`;
//! - there is no way to send STORE, EXPUNGE, MOVE, COPY, APPEND,
//!   DELETE or anything else: the async-imap session is private here.
//!
//! `SentFiler` (capture/send-mails, iCloud only: the owner's exception
//! of 2 Oct 2026) adds exactly one write, APPEND of a whole new message
//! to the Sent folder it was opened on; it cannot change or remove one.
//!
//! Errors are `ErrorCode`s only: the server's own text (which may echo
//! what was sent) is dropped, never stored or logged.

use std::time::Duration;

use std::borrow::Cow;

use async_imap::imap_proto::types::{BodyStructure, ContentDisposition, ContentEncoding};
use async_imap::types::{Fetch, NameAttribute};
use chrono::{DateTime, NaiveDate, Utc};
use futures_util::StreamExt;
use mail_parser::{MessageParser, MimeHeaders};

use super::guard::Guarded;
use super::net::{self, MailStream};
use super::{ErrorCode, MailConfig};

const LOGIN_TIMEOUT: Duration = Duration::from_secs(30);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(90);

/// Response-size cap for a connection that only tests or opens a mailbox
/// (greeting, LOGIN, EXAMINE, LOGOUT): every one of those is tiny.
pub(crate) const OPEN_RESPONSE_MAX: usize = 64 * 1024;
/// Response-size cap for a copy: a `SEARCH` over a large mailbox is a
/// single line that grows with it, and a whole small message comes back
/// in one response, so this is generous — but far below the half-gigabyte
/// a hostile server could otherwise make the client buffer.
pub(crate) const COPY_RESPONSE_MAX: usize = 16 * 1024 * 1024;
/// While reading one part on the person's request (an attachment, the
/// embedded images of a mail): room for the largest part served,
/// transfer-encoded.
pub(crate) const PART_RESPONSE_MAX: usize = 48 * 1024 * 1024;

/// The fetch items, in one place. All of them leave `\Seen` alone.
pub(crate) const FETCH_META: &str = "(UID RFC822.SIZE INTERNALDATE FLAGS)";
/// capture/mark-mails-read — whether messages were read elsewhere.
/// FETCH FLAGS reads flags, it never sets one.
pub(crate) const FETCH_FLAGS: &str = "(UID FLAGS)";
pub(crate) const FETCH_FULL: &str = "(UID BODY.PEEK[])";
pub(crate) const FETCH_STRUCTURE: &str = "(UID BODYSTRUCTURE BODY.PEEK[HEADER])";

fn fetch_part_items(path: &[u32], max_bytes: u32) -> String {
    let path: Vec<String> = path.iter().map(u32::to_string).collect();
    format!("(UID BODY.PEEK[{}]<0.{max_bytes}>)", path.join("."))
}

/// A folder the server lists.
#[derive(Debug, Clone)]
pub(crate) struct RemoteFolder {
    /// As sent by the server (modified UTF-7): reused verbatim.
    pub name: String,
    pub delimiter: Option<String>,
    pub sent: bool,
    pub selectable: bool,
}

/// What a FETCH of `FETCH_META` says about one message.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Meta {
    pub uid: u32,
    pub size: Option<u32>,
    pub internal_date: Option<DateTime<Utc>>,
    /// `\Seen` in the real mailbox.
    pub seen: bool,
}

fn is_seen(f: &Fetch) -> bool {
    f.flags()
        .any(|flag| matches!(flag, async_imap::types::Flag::Seen))
}

/// One leaf of a message's MIME tree, from BODYSTRUCTURE.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Part {
    /// IMAP part number (`[1]`, `[2, 1]`…).
    pub path: Vec<u32>,
    /// `type/subtype`, lowercase.
    pub mime: String,
    pub charset: Option<String>,
    /// Content-Transfer-Encoding, lowercase.
    pub encoding: String,
    /// Encoded size in bytes.
    pub size: u32,
    pub name: Option<String>,
    pub attachment: bool,
    /// Content-ID, normalised (`html::normalize_cid`): how the HTML refers
    /// to an embedded image.
    pub cid: Option<String>,
}

fn imap_error(e: async_imap::error::Error) -> ErrorCode {
    use async_imap::error::Error;
    match e {
        // A response the parser rejects — or one the read guard refuses
        // for being nested too deep or too large — reaches us as an
        // `io::Error` of kind `Other`, not as a network fault. It is the
        // message, not the link, that is wrong: `Protocol`, so one bad
        // message is skipped rather than retried as if unreachable.
        Error::Io(io) if io.kind() == std::io::ErrorKind::Other => ErrorCode::Protocol,
        Error::Io(_) | Error::ConnectionLost => ErrorCode::Unreachable,
        Error::Bad(_) | Error::No(_) | Error::Parse(_) | Error::Validate(_) | Error::Append => {
            ErrorCode::Protocol
        }
        _ => ErrorCode::Other,
    }
}

async fn timed<T>(
    limit: Duration,
    fut: impl std::future::Future<Output = Result<T, async_imap::error::Error>>,
) -> Result<T, ErrorCode> {
    match tokio::time::timeout(limit, fut).await {
        Ok(r) => r.map_err(imap_error),
        Err(_) => Err(ErrorCode::Timeout),
    }
}

type RawSession = async_imap::Session<Guarded<MailStream>>;

/// Connect under the guard, read the greeting, log in.
async fn login(
    host: &str,
    port: u16,
    username: &str,
    password: &str,
    cfg: &MailConfig,
    max_response: usize,
) -> Result<RawSession, ErrorCode> {
    let stream = net::connect(host, port, cfg).await?;
    let mut client = async_imap::Client::new(Guarded::new(stream, max_response));
    match tokio::time::timeout(LOGIN_TIMEOUT, client.read_response()).await {
        Err(_) => return Err(ErrorCode::Timeout),
        Ok(Err(_)) | Ok(Ok(None)) => return Err(ErrorCode::Unreachable),
        Ok(Ok(Some(_greeting))) => {}
    }
    match tokio::time::timeout(LOGIN_TIMEOUT, client.login(username, password)).await {
        Err(_) => Err(ErrorCode::Timeout),
        Ok(Ok(session)) => Ok(session),
        // NO to LOGIN: the server refused these credentials.
        Ok(Err((async_imap::error::Error::No(_), _))) => Err(ErrorCode::AuthFailed),
        Ok(Err((e, _))) => Err(imap_error(e)),
    }
}

pub(crate) struct ReadOnlySession {
    session: RawSession,
}

impl ReadOnlySession {
    /// Connect under the guard, read the greeting, log in. `max_response`
    /// caps how large any single server response may grow before the read
    /// guard refuses it.
    pub(crate) async fn open(
        host: &str,
        port: u16,
        username: &str,
        password: &str,
        cfg: &MailConfig,
        max_response: usize,
    ) -> Result<Self, ErrorCode> {
        let session = login(host, port, username, password, cfg, max_response).await?;
        Ok(Self { session })
    }

    pub(crate) async fn folders(&mut self) -> Result<Vec<RemoteFolder>, ErrorCode> {
        let session = &mut self.session;
        timed(COMMAND_TIMEOUT, async move {
            let mut stream = session.list(Some(""), Some("*")).await?;
            let mut out = Vec::new();
            while let Some(name) = stream.next().await {
                let name = name?;
                let attrs = name.attributes();
                out.push(RemoteFolder {
                    name: name.name().to_string(),
                    delimiter: name.delimiter().map(str::to_string),
                    sent: attrs.iter().any(|a| matches!(a, NameAttribute::Sent)),
                    selectable: !attrs.iter().any(|a| matches!(a, NameAttribute::NoSelect)),
                });
            }
            Ok(out)
        })
        .await
    }

    /// Open a folder read-only; its UIDVALIDITY.
    pub(crate) async fn examine(&mut self, name: &str) -> Result<u32, ErrorCode> {
        let mailbox = timed(COMMAND_TIMEOUT, self.session.examine(name)).await?;
        mailbox.uid_validity.ok_or(ErrorCode::Protocol)
    }

    /// UIDs above `after` received since `since`, ascending.
    pub(crate) async fn search_uids(
        &mut self,
        after: u32,
        since: NaiveDate,
    ) -> Result<Vec<u32>, ErrorCode> {
        let query = format!(
            "UID {}:* SINCE {}",
            after.saturating_add(1),
            since.format("%-d-%b-%Y")
        );
        let found = timed(COMMAND_TIMEOUT, self.session.uid_search(query)).await?;
        // `n:*` names the highest UID even when it is below n.
        let mut uids: Vec<u32> = found.into_iter().filter(|u| *u > after).collect();
        uids.sort_unstable();
        Ok(uids)
    }

    async fn fetch(&mut self, uids: &[u32], items: &str) -> Result<Vec<Fetch>, ErrorCode> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let set: Vec<String> = uids.iter().map(u32::to_string).collect();
        let set = set.join(",");
        let session = &mut self.session;
        timed(COMMAND_TIMEOUT, async move {
            let mut stream = session.uid_fetch(set, items).await?;
            let mut out = Vec::new();
            while let Some(f) = stream.next().await {
                out.push(f?);
            }
            Ok(out)
        })
        .await
    }

    pub(crate) async fn fetch_meta(&mut self, uids: &[u32]) -> Result<Vec<Meta>, ErrorCode> {
        Ok(self
            .fetch(uids, FETCH_META)
            .await?
            .iter()
            .filter_map(|f| {
                Some(Meta {
                    uid: f.uid?,
                    size: f.size,
                    internal_date: f.internal_date().map(|d| d.with_timezone(&Utc)),
                    seen: is_seen(f),
                })
            })
            .collect())
    }

    /// The UIDs, among these, read in the real mailbox.
    pub(crate) async fn fetch_seen(&mut self, uids: &[u32]) -> Result<Vec<u32>, ErrorCode> {
        Ok(self
            .fetch(uids, FETCH_FLAGS)
            .await?
            .iter()
            .filter(|f| is_seen(f))
            .filter_map(|f| f.uid)
            .collect())
    }

    /// Whole messages (only called under a size cap).
    pub(crate) async fn fetch_full(
        &mut self,
        uids: &[u32],
    ) -> Result<Vec<(u32, Vec<u8>)>, ErrorCode> {
        Ok(self
            .fetch(uids, FETCH_FULL)
            .await?
            .iter()
            .filter_map(|f| Some((f.uid?, f.body()?.to_vec())))
            .collect())
    }

    /// The header and the MIME tree of one message, without any body.
    pub(crate) async fn fetch_structure(
        &mut self,
        uid: u32,
    ) -> Result<Option<(Vec<u8>, Vec<Part>)>, ErrorCode> {
        let fetched = self.fetch(&[uid], FETCH_STRUCTURE).await?;
        let Some(f) = fetched.iter().find(|f| f.uid == Some(uid)) else {
            return Ok(None);
        };
        let header = f.header().map(<[u8]>::to_vec).unwrap_or_default();
        let mut parts = Vec::new();
        if let Some(bs) = f.bodystructure() {
            flatten(bs, &[], &mut parts);
        }
        Ok(Some((header, parts)))
    }

    /// The first `max_bytes` of one part, still transfer-encoded.
    pub(crate) async fn fetch_part(
        &mut self,
        uid: u32,
        path: &[u32],
        max_bytes: u32,
    ) -> Result<Option<Vec<u8>>, ErrorCode> {
        use async_imap::imap_proto::types::SectionPath;
        let fetched = self
            .fetch(&[uid], &fetch_part_items(path, max_bytes))
            .await?;
        let section = SectionPath::Part(path.to_vec(), None);
        Ok(fetched
            .iter()
            .find(|f| f.uid == Some(uid))
            .and_then(|f| f.section(&section))
            .map(<[u8]>::to_vec))
    }

    pub(crate) async fn logout(mut self) {
        let _ = tokio::time::timeout(Duration::from_secs(5), self.session.logout()).await;
    }
}

/// Sending a whole message, attachments included, may take a while.
const APPEND_TIMEOUT: Duration = Duration::from_secs(300);

/// A Message-ID Devotion made (`<uuid>@<domain>`), safe inside a quoted
/// search string.
fn searchable_id(message_id: &str) -> Option<&str> {
    let ok = !message_id.is_empty()
        && message_id.len() <= 255
        && message_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@.-_+".contains(&b));
    ok.then_some(message_id)
}

/// capture/send-mails — files a mail Devotion sent in the Sent folder of
/// a mailbox whose provider does not (iCloud). Its commands: LOGIN,
/// EXAMINE and UID SEARCH on that folder, APPEND to it, LOGOUT.
pub(crate) struct SentFiler {
    session: RawSession,
    folder: String,
}

impl SentFiler {
    /// Log in and open `folder` read-only, for the search.
    pub(crate) async fn open(
        host: &str,
        port: u16,
        username: &str,
        password: &str,
        cfg: &MailConfig,
        folder: &str,
    ) -> Result<Self, ErrorCode> {
        let session = login(host, port, username, password, cfg, OPEN_RESPONSE_MAX).await?;
        let mut filer = Self {
            session,
            folder: folder.to_string(),
        };
        timed(COMMAND_TIMEOUT, filer.session.examine(folder)).await?;
        Ok(filer)
    }

    /// Whether the folder already holds a message with this Message-ID
    /// (a previous attempt whose answer was lost).
    pub(crate) async fn holds(&mut self, message_id: &str) -> Result<bool, ErrorCode> {
        let id = searchable_id(message_id).ok_or(ErrorCode::Protocol)?;
        let found = timed(
            COMMAND_TIMEOUT,
            self.session
                .uid_search(format!("HEADER Message-ID \"{id}\"")),
        )
        .await?;
        Ok(!found.is_empty())
    }

    /// Add `message`, marked read, dated when it was sent.
    pub(crate) async fn append(
        &mut self,
        message: &[u8],
        sent_at: DateTime<Utc>,
    ) -> Result<(), ErrorCode> {
        let date = format!("\"{}\"", sent_at.format("%d-%b-%Y %H:%M:%S +0000"));
        timed(
            APPEND_TIMEOUT,
            self.session
                .append(&self.folder, Some("(\\Seen)"), Some(&date), message),
        )
        .await
    }

    pub(crate) async fn logout(mut self) {
        let _ = tokio::time::timeout(Duration::from_secs(5), self.session.logout()).await;
    }
}

fn param<'a>(params: &'a Option<Vec<(Cow<'_, str>, Cow<'_, str>)>>, key: &str) -> Option<&'a str> {
    params
        .as_ref()?
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_ref())
}

/// Keep only characters safe inside a header, dropping what could break
/// its structure (`;`, `=`, quotes, CR, LF).
fn header_token(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '\r' | '\n' | ';' | '=' | '"'))
        .collect()
}

/// Append `key=value` parameters to a header, verbatim but safe: an
/// extended (`*`) parameter carries an RFC 2231 token and is never
/// quoted; any other value is quoted and its quotes escaped.
fn append_params(header: &mut String, params: Option<&[(Cow<'_, str>, Cow<'_, str>)]>) {
    use std::fmt::Write as _;
    let Some(params) = params else {
        return;
    };
    for (k, v) in params {
        let key = header_token(k);
        if key.is_empty() {
            continue;
        }
        let value = v.replace(['\r', '\n'], " ");
        if k.ends_with('*') {
            let _ = write!(header, "; {key}={}", value.replace([';', ' '], ""));
        } else {
            let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
            let _ = write!(header, "; {key}=\"{escaped}\"");
        }
    }
}

/// The attachment's filename, decoded. BODYSTRUCTURE gives its
/// parameters still encoded (RFC 2047 encoded-words, RFC 2231
/// continuations split across keys); rebuilding the header and parsing it
/// lets mail-parser apply the same decoding as for a whole message, so a
/// large mail's attachment reads like a small one's.
fn decoded_filename(
    ct_params: &Option<Vec<(Cow<'_, str>, Cow<'_, str>)>>,
    disposition: Option<&ContentDisposition<'_>>,
) -> Option<String> {
    use std::fmt::Write as _;
    let mut header = String::from("Content-Type: application/octet-stream");
    append_params(&mut header, ct_params.as_deref());
    header.push_str("\r\n");
    if let Some(d) = disposition {
        let _ = write!(header, "Content-Disposition: {}", header_token(&d.ty));
        append_params(&mut header, d.params.as_deref());
        header.push_str("\r\n");
    }
    header.push_str("\r\n");
    MessageParser::default()
        .parse(header.as_bytes())
        .and_then(|m| m.attachment_name().map(str::to_string))
}

/// The leaves of a BODYSTRUCTURE, numbered as IMAP numbers them: a
/// single-part message is part 1; the children of a multipart are its
/// number plus `.1`, `.2`… An attached message is one leaf (never
/// opened).
pub(crate) fn flatten(bs: &BodyStructure<'_>, prefix: &[u32], out: &mut Vec<Part>) {
    let (common, other) = match bs {
        BodyStructure::Multipart { bodies, .. } => {
            for (i, child) in bodies.iter().enumerate() {
                let mut path = prefix.to_vec();
                path.push(i as u32 + 1);
                flatten(child, &path, out);
            }
            return;
        }
        BodyStructure::Basic { common, other, .. }
        | BodyStructure::Text { common, other, .. }
        | BodyStructure::Message { common, other, .. } => (common, other),
    };
    let path = if prefix.is_empty() {
        vec![1]
    } else {
        prefix.to_vec()
    };
    let disposition = common.disposition.as_ref();
    let name = decoded_filename(&common.ty.params, disposition);
    let encoding = match &other.transfer_encoding {
        ContentEncoding::SevenBit => "7bit".to_string(),
        ContentEncoding::EightBit => "8bit".to_string(),
        ContentEncoding::Binary => "binary".to_string(),
        ContentEncoding::Base64 => "base64".to_string(),
        ContentEncoding::QuotedPrintable => "quoted-printable".to_string(),
        ContentEncoding::Other(o) => o.to_ascii_lowercase(),
    };
    out.push(Part {
        path,
        mime: format!("{}/{}", common.ty.ty, common.ty.subtype).to_ascii_lowercase(),
        charset: param(&common.ty.params, "charset").map(str::to_string),
        encoding,
        size: other.octets,
        name,
        attachment: disposition.is_some_and(|d| d.ty.eq_ignore_ascii_case("attachment")),
        cid: other
            .id
            .as_deref()
            .map(super::html::normalize_cid)
            .filter(|c| !c.is_empty()),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_fetch_reads_without_marking_seen() {
        for items in [
            FETCH_META.to_string(),
            FETCH_FLAGS.to_string(),
            FETCH_FULL.to_string(),
            FETCH_STRUCTURE.to_string(),
            fetch_part_items(&[2, 1], 4096),
        ] {
            let upper = items.to_ascii_uppercase();
            assert!(
                !upper.contains("BODY[")
                    && !upper.contains("RFC822 ")
                    && !upper.contains("RFC822.TEXT"),
                "{items}"
            );
        }
        assert_eq!(
            fetch_part_items(&[2, 1], 4096),
            "(UID BODY.PEEK[2.1]<0.4096>)"
        );
    }

    /// Flatten a real server BODYSTRUCTURE line the way the client does.
    fn parts_of(fetch_line: &[u8]) -> Vec<Part> {
        use async_imap::imap_proto::types::{AttributeValue, Response};
        let (_, resp) = async_imap::imap_proto::parser::parse_response(fetch_line).expect("parse");
        let Response::Fetch(_, attrs) = resp else {
            panic!("not a FETCH response")
        };
        let bs = attrs
            .into_iter()
            .find_map(|a| match a {
                AttributeValue::BodyStructure(b) => Some(b),
                _ => None,
            })
            .expect("a BODYSTRUCTURE");
        let mut out = Vec::new();
        flatten(&bs, &[], &mut out);
        out
    }

    #[test]
    fn an_encoded_word_attachment_name_is_decoded() {
        // Gmail/Outlook shape: the filename as an RFC 2047 encoded-word.
        let line = b"* 1 FETCH (BODYSTRUCTURE ((\"text\" \"plain\" (\"charset\" \"utf-8\") \
            NIL NIL \"7bit\" 10 1 NIL NIL NIL)(\"application\" \"pdf\" \
            (\"name\" \"=?UTF-8?Q?Relev=C3=A9_mars=2Epdf?=\") NIL NIL \"base64\" 1000 NIL \
            (\"attachment\" (\"filename\" \"=?UTF-8?Q?Relev=C3=A9_mars=2Epdf?=\")) NIL NIL) \
            \"mixed\" NIL NIL NIL))\r\n";
        let parts = parts_of(line);
        let pdf = parts.iter().find(|p| p.mime == "application/pdf").unwrap();
        assert_eq!(pdf.name.as_deref(), Some("Relevé mars.pdf"));
    }

    #[test]
    fn an_rfc_2231_extended_attachment_name_is_decoded() {
        // Apple Mail/Thunderbird shape: filename*=charset''percent-encoded.
        let line = b"* 1 FETCH (BODYSTRUCTURE ((\"text\" \"plain\" (\"charset\" \"utf-8\") \
            NIL NIL \"7bit\" 10 1 NIL NIL NIL)(\"application\" \"pdf\" NIL NIL NIL \"base64\" 1000 \
            NIL (\"attachment\" (\"filename*\" \"utf-8''Relev%C3%A9%20mars.pdf\")) NIL NIL) \
            \"mixed\" NIL NIL NIL))\r\n";
        let parts = parts_of(line);
        let pdf = parts.iter().find(|p| p.mime == "application/pdf").unwrap();
        assert_eq!(pdf.name.as_deref(), Some("Relevé mars.pdf"));
    }
}
