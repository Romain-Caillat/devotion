//! capture/send-mails — the SMTP client: one message, one connection.
//!
//! - The connection goes through the same guard as the reading one
//!   (`net`): resolved once, every address public unless allowed, the
//!   certificate always checked.
//! - **Direct TLS** (Gmail, 465) or **STARTTLS** (iCloud, 587). STARTTLS
//!   must be offered, or nothing more is sent; bytes a server pushes
//!   before the upgrade are refused (they could not have been
//!   protected); EHLO is asked again over TLS. The password only ever
//!   travels encrypted.
//! - Every reply is bounded (line length, line count) and timed, like the
//!   IMAP guard: a hostile server can neither hold nor flood the host.
//! - The envelope comes from parsed addresses only; the message is sent
//!   with every line ending made CRLF and every leading dot doubled, so
//!   no line of it can end the DATA early (SMTP smuggling).
//! - Nothing here logs a command: `AUTH` carries the password.

use std::time::Duration;

use base64::Engine as _;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};

use super::{ErrorCode, MailConfig, net};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);
/// The answer to the end of DATA: the server may scan the message.
const DATA_TIMEOUT: Duration = Duration::from_secs(120);
const LINE_MAX: usize = 2048;
const REPLY_LINES_MAX: usize = 64;
/// What EHLO says: an address literal, as clients without a host name do.
const HELLO: &str = "[127.0.0.1]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Security {
    /// TLS from the first byte (port 465).
    Tls,
    /// Plain, then STARTTLS (port 587).
    StartTls,
}

impl Security {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Tls => "tls",
            Self::StartTls => "starttls",
        }
    }

    pub(crate) fn parse(s: &str) -> Option<Self> {
        match s {
            "tls" => Some(Self::Tls),
            "starttls" => Some(Self::StartTls),
            _ => None,
        }
    }
}

/// Where and as whom to send. Not `Debug`: it carries the password.
pub(crate) struct SmtpTarget<'a> {
    pub host: &'a str,
    pub port: u16,
    pub security: Security,
    pub username: &'a str,
    pub password: &'a str,
}

/// One message: the envelope (bare addresses, already parsed) and the
/// message as lettre formatted it.
pub(crate) struct Outgoing<'a> {
    pub from: &'a str,
    pub to: &'a [String],
    pub data: &'a [u8],
}

struct Reply {
    code: u16,
    lines: Vec<String>,
}

impl Reply {
    fn class(&self) -> u16 {
        self.code / 100
    }
}

struct Conn<S> {
    io: BufReader<S>,
}

async fn timed<T>(
    limit: Duration,
    fut: impl std::future::Future<Output = Result<T, ErrorCode>>,
) -> Result<T, ErrorCode> {
    tokio::time::timeout(limit, fut)
        .await
        .map_err(|_| ErrorCode::Timeout)?
}

impl<S: AsyncRead + AsyncWrite + Unpin> Conn<S> {
    fn new(stream: S) -> Self {
        Self {
            io: BufReader::new(stream),
        }
    }

    /// One reply, every line bounded.
    async fn reply_within(&mut self, limit: Duration) -> Result<Reply, ErrorCode> {
        timed(limit, async {
            let mut lines = Vec::new();
            loop {
                if lines.len() >= REPLY_LINES_MAX {
                    return Err(ErrorCode::Protocol);
                }
                let mut buf = Vec::new();
                let n = (&mut self.io)
                    .take(LINE_MAX as u64)
                    .read_until(b'\n', &mut buf)
                    .await
                    .map_err(|_| ErrorCode::Unreachable)?;
                if n == 0 {
                    return Err(ErrorCode::Unreachable);
                }
                if !buf.ends_with(b"\n") {
                    return Err(ErrorCode::Protocol);
                }
                let line = String::from_utf8_lossy(&buf)
                    .trim_end_matches(['\r', '\n'])
                    .to_string();
                let code = line
                    .get(..3)
                    .filter(|c| c.bytes().all(|b| b.is_ascii_digit()))
                    .and_then(|c| c.parse::<u16>().ok())
                    .ok_or(ErrorCode::Protocol)?;
                let more = line.as_bytes().get(3) == Some(&b'-');
                lines.push(line.get(4..).unwrap_or("").to_string());
                if !more {
                    return Ok(Reply { code, lines });
                }
            }
        })
        .await
    }

    async fn reply(&mut self) -> Result<Reply, ErrorCode> {
        self.reply_within(COMMAND_TIMEOUT).await
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<(), ErrorCode> {
        timed(COMMAND_TIMEOUT, async {
            let stream = self.io.get_mut();
            stream
                .write_all(bytes)
                .await
                .map_err(|_| ErrorCode::Unreachable)?;
            stream.flush().await.map_err(|_| ErrorCode::Unreachable)
        })
        .await
    }

    async fn command(&mut self, line: &str) -> Result<Reply, ErrorCode> {
        self.write(format!("{line}\r\n").as_bytes()).await?;
        self.reply().await
    }

    async fn ehlo(&mut self) -> Result<Vec<String>, ErrorCode> {
        let r = self.command(&format!("EHLO {HELLO}")).await?;
        if r.code != 250 {
            return Err(ErrorCode::Protocol);
        }
        Ok(r.lines.iter().map(|l| l.to_ascii_uppercase()).collect())
    }
}

fn offers(caps: &[String], word: &str) -> bool {
    caps.iter()
        .any(|c| c.split_whitespace().next() == Some(word))
}

fn auth_methods(caps: &[String]) -> Vec<String> {
    caps.iter()
        .filter_map(|c| c.strip_prefix("AUTH ").or_else(|| c.strip_prefix("AUTH=")))
        .flat_map(|m| m.split_whitespace().map(str::to_string))
        .collect()
}

/// Every line ending made CRLF (a bare CR or LF too), every line that
/// starts with a dot given a second one, and the final CRLF: nothing in
/// the message can end the DATA before its end.
pub(crate) fn dot_stuffed(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / 50 + 8);
    let mut at_line_start = true;
    let mut i = 0;
    while i < data.len() {
        let b = data[i];
        if b == b'\r' || b == b'\n' {
            if b == b'\r' && data.get(i + 1) == Some(&b'\n') {
                i += 1;
            }
            out.extend_from_slice(b"\r\n");
            at_line_start = true;
        } else {
            if at_line_start && b == b'.' {
                out.push(b'.');
            }
            out.push(b);
            at_line_start = false;
        }
        i += 1;
    }
    if !at_line_start || out.is_empty() {
        out.extend_from_slice(b"\r\n");
    }
    out
}

async fn authenticate<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut Conn<S>,
    caps: &[String],
    t: &SmtpTarget<'_>,
) -> Result<(), ErrorCode> {
    let b64 = |s: &[u8]| base64::engine::general_purpose::STANDARD.encode(s);
    let methods = auth_methods(caps);
    let reply = if methods.iter().any(|m| m == "PLAIN") {
        let mut token = vec![0u8];
        token.extend_from_slice(t.username.as_bytes());
        token.push(0);
        token.extend_from_slice(t.password.as_bytes());
        conn.command(&format!("AUTH PLAIN {}", b64(&token))).await?
    } else if methods.iter().any(|m| m == "LOGIN") {
        if conn.command("AUTH LOGIN").await?.code != 334 {
            return Err(ErrorCode::Protocol);
        }
        if conn.command(&b64(t.username.as_bytes())).await?.code != 334 {
            return Err(ErrorCode::AuthFailed);
        }
        conn.command(&b64(t.password.as_bytes())).await?
    } else {
        return Err(ErrorCode::Protocol);
    };
    match reply.code {
        235 => Ok(()),
        // 535 bad credentials, 534 "application-specific password
        // required" (Gmail), 454 temporary failure.
        530..=539 | 454 => Err(ErrorCode::AuthFailed),
        _ => Err(ErrorCode::Protocol),
    }
}

async fn transaction<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut Conn<S>,
    mail: &Outgoing<'_>,
) -> Result<(), ErrorCode> {
    let r = conn.command(&format!("MAIL FROM:<{}>", mail.from)).await?;
    if r.class() != 2 {
        return Err(ErrorCode::MessageRefused);
    }
    for to in mail.to {
        let r = conn.command(&format!("RCPT TO:<{to}>")).await?;
        if r.class() != 2 {
            return Err(ErrorCode::RecipientRefused);
        }
    }
    if conn.command("DATA").await?.code != 354 {
        return Err(ErrorCode::MessageRefused);
    }
    let mut body = dot_stuffed(mail.data);
    body.extend_from_slice(b".\r\n");
    // From here on, a silence means "maybe sent": never retried blindly.
    conn.write(&body)
        .await
        .map_err(|_| ErrorCode::OutcomeUnknown)?;
    match conn.reply_within(DATA_TIMEOUT).await {
        Ok(r) if r.code == 250 => Ok(()),
        Ok(_) => Err(ErrorCode::MessageRefused),
        Err(_) => Err(ErrorCode::OutcomeUnknown),
    }
}

/// After the greeting and over TLS: EHLO, sign in, then send `mail` (or
/// only check the sign-in when `None`), then QUIT.
async fn secured<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut Conn<S>,
    caps: Vec<String>,
    t: &SmtpTarget<'_>,
    mail: Option<&Outgoing<'_>>,
) -> Result<(), ErrorCode> {
    authenticate(conn, &caps, t).await?;
    if let Some(mail) = mail {
        transaction(conn, mail).await?;
    }
    let _ = conn.command("QUIT").await;
    Ok(())
}

async fn greeted<S: AsyncRead + AsyncWrite + Unpin>(conn: &mut Conn<S>) -> Result<(), ErrorCode> {
    let r = conn.reply().await?;
    if r.code == 220 {
        Ok(())
    } else {
        Err(ErrorCode::Unreachable)
    }
}

async fn run(
    cfg: &MailConfig,
    t: &SmtpTarget<'_>,
    mail: Option<&Outgoing<'_>>,
) -> Result<(), ErrorCode> {
    let (tcp, peer) = net::connect_tcp(t.host, t.port, cfg).await?;
    match t.security {
        Security::Tls => {
            let tls = net::start_tls(tcp, peer, t.host, cfg).await?;
            let mut conn = Conn::new(tls);
            greeted(&mut conn).await?;
            let caps = conn.ehlo().await?;
            secured(&mut conn, caps, t, mail).await
        }
        Security::StartTls => {
            let mut plain = Conn::new(tcp);
            greeted(&mut plain).await?;
            let caps = plain.ehlo().await?;
            if !offers(&caps, "STARTTLS") {
                // Never sign in or send in clear.
                return Err(ErrorCode::Tls);
            }
            if plain.command("STARTTLS").await?.code != 220 {
                return Err(ErrorCode::Tls);
            }
            // Bytes already there were sent before the upgrade: no TLS
            // protected them (a man in the middle's injection).
            if !plain.io.buffer().is_empty() {
                return Err(ErrorCode::Protocol);
            }
            let tls = net::start_tls(plain.io.into_inner(), peer, t.host, cfg).await?;
            let mut conn = Conn::new(tls);
            let caps = conn.ehlo().await?;
            secured(&mut conn, caps, t, mail).await
        }
    }
}

/// Send one message.
pub(crate) async fn send(
    cfg: &MailConfig,
    t: &SmtpTarget<'_>,
    mail: &Outgoing<'_>,
) -> Result<(), ErrorCode> {
    run(cfg, t, Some(mail)).await
}

/// Connect and sign in, send nothing.
pub(crate) async fn test(cfg: &MailConfig, t: &SmtpTarget<'_>) -> Result<(), ErrorCode> {
    run(cfg, t, None).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_line_of_the_message_can_end_the_data_early() {
        assert_eq!(dot_stuffed(b"a\r\n.\r\nb"), b"a\r\n..\r\nb\r\n");
        assert_eq!(dot_stuffed(b"a\n.\nb\n"), b"a\r\n..\r\nb\r\n");
        assert_eq!(dot_stuffed(b"a\r.\rb"), b"a\r\n..\r\nb\r\n");
        assert_eq!(dot_stuffed(b".start"), b"..start\r\n");
        assert_eq!(dot_stuffed(b"x\r\n"), b"x\r\n");
        // No bare CR or LF survives.
        let out = dot_stuffed(b"1\n2\r3\r\n4");
        for (i, b) in out.iter().enumerate() {
            if *b == b'\n' {
                assert_eq!(out[i - 1], b'\r');
            }
            if *b == b'\r' {
                assert_eq!(out[i + 1], b'\n');
            }
        }
    }

    #[test]
    fn capabilities_are_read_as_words() {
        let caps: Vec<String> = [
            "SMTP.GMAIL.COM AT YOUR SERVICE",
            "AUTH LOGIN PLAIN XOAUTH2",
            "STARTTLS",
            "8BITMIME",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert!(offers(&caps, "STARTTLS"));
        assert!(!offers(&caps, "STARTTL"));
        assert_eq!(auth_methods(&caps), vec!["LOGIN", "PLAIN", "XOAUTH2"]);
        assert_eq!(Security::parse("starttls"), Some(Security::StartTls));
        assert_eq!(Security::parse("ssl"), None);
    }
}
