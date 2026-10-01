//! A read guard that bounds what the IMAP response parser can ever see.
//!
//! `imap-proto` parses a BODYSTRUCTURE by recursing once per nested
//! `(`, and `async-imap` parses every line it reads whatever command is
//! in flight (the greeting included), on a task with a small stack. A
//! server that answers with a few kilobytes of deeply nested parentheses
//! would overflow that stack and abort the whole process; one that
//! announces a half-gigabyte literal would exhaust its memory. Neither
//! is stopped by a size cap alone: one byte of `(` costs kilobytes of
//! stack.
//!
//! This guard sits under the TLS stream and above `async-imap`. As the
//! bytes of each response pass through it counts the *structural*
//! parenthesis depth — skipping quoted strings and literal octets, which
//! carry mail content, not structure — and the bytes of the current
//! response. Past either limit it returns an I/O error, so `async-imap`
//! never parses input deep or large enough to hurt. Depth and the byte
//! count reset at the end of each response (a bare LF outside a literal),
//! so one response's quoting or size never bleeds into the next.

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// Deepest structural nesting allowed in a single response. Real MIME
/// trees are a handful deep; this is far above anything legitimate and
/// far below the ~300 levels that overflow a 2 MB stack.
const MAX_DEPTH: u32 = 64;

/// The error the guard raises; `ErrorKind::Other`, like a parse failure,
/// so it maps to `Protocol` rather than a network fault.
fn tripped(what: &'static str) -> io::Error {
    io::Error::other(GuardTrip(what))
}

#[derive(Debug)]
struct GuardTrip(&'static str);

impl std::fmt::Display for GuardTrip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "IMAP response rejected: {}", self.0)
    }
}

impl std::error::Error for GuardTrip {}

#[derive(Debug, Clone, Copy)]
enum ScanState {
    /// Structural text: parentheses count here.
    Normal,
    /// Inside a quoted string; `escaped` after a backslash.
    Quoted { escaped: bool },
    /// Reading the length of a `{n}` literal.
    LiteralLen { n: u64 },
    /// `}` seen, consuming the CRLF before the `n` octets.
    LiteralCrlf { n: u64 },
    /// Skipping the `remaining` opaque octets of a literal.
    LiteralBody { remaining: u64 },
}

/// The byte-level scanner. One per connection.
#[derive(Debug)]
struct Scan {
    depth: u32,
    /// Bytes of the current response so far (reset at its end).
    bytes: usize,
    max_response: usize,
    state: ScanState,
}

impl Scan {
    fn new(max_response: usize) -> Self {
        Self {
            depth: 0,
            bytes: 0,
            max_response,
            state: ScanState::Normal,
        }
    }

    /// The response ended: forget its depth, size and quoting.
    fn end_response(&mut self) {
        self.depth = 0;
        self.bytes = 0;
        self.state = ScanState::Normal;
    }

    fn feed(&mut self, bytes: &[u8]) -> io::Result<()> {
        for &b in bytes {
            // Every byte counts toward the response size, octets of a
            // literal included: that is what caps a giant literal.
            self.bytes = self.bytes.saturating_add(1);
            if self.bytes > self.max_response {
                return Err(tripped("response too large"));
            }
            // A bare LF ends the response in every state but inside a
            // literal: a quoted string cannot hold CR or LF, so an
            // unterminated quote never swallows the next line's structure.
            // A literal's own intro CRLF and body are handled in their
            // states below.
            if b == b'\n'
                && !matches!(
                    self.state,
                    ScanState::LiteralCrlf { .. } | ScanState::LiteralBody { .. }
                )
            {
                self.end_response();
                continue;
            }
            match self.state {
                ScanState::Normal => match b {
                    b'(' => {
                        self.depth += 1;
                        if self.depth > MAX_DEPTH {
                            return Err(tripped("structure nested too deep"));
                        }
                    }
                    b')' => self.depth = self.depth.saturating_sub(1),
                    b'"' => self.state = ScanState::Quoted { escaped: false },
                    b'{' => self.state = ScanState::LiteralLen { n: 0 },
                    _ => {}
                },
                ScanState::Quoted { escaped: true } => {
                    self.state = ScanState::Quoted { escaped: false };
                }
                ScanState::Quoted { escaped: false } => match b {
                    b'\\' => self.state = ScanState::Quoted { escaped: true },
                    b'"' => self.state = ScanState::Normal,
                    _ => {}
                },
                ScanState::LiteralLen { n } => match b {
                    b'0'..=b'9' => {
                        let n = n.saturating_mul(10).saturating_add(u64::from(b - b'0'));
                        if n > self.max_response as u64 {
                            return Err(tripped("literal too large"));
                        }
                        self.state = ScanState::LiteralLen { n };
                    }
                    b'}' => self.state = ScanState::LiteralCrlf { n },
                    // Not a literal after all (`{` is only ever a literal
                    // in a valid response); treat it as ordinary text.
                    _ => self.state = ScanState::Normal,
                },
                ScanState::LiteralCrlf { n } => {
                    // Consume CR, then on LF start (or skip) the octets.
                    if b == b'\n' {
                        self.state = if n == 0 {
                            ScanState::Normal
                        } else {
                            ScanState::LiteralBody { remaining: n }
                        };
                    } else if b != b'\r' {
                        // Malformed; back to structural text.
                        self.state = ScanState::Normal;
                    }
                }
                ScanState::LiteralBody { remaining } => {
                    let remaining = remaining - 1;
                    self.state = if remaining == 0 {
                        ScanState::Normal
                    } else {
                        ScanState::LiteralBody { remaining }
                    };
                }
            }
        }
        Ok(())
    }
}

/// Wraps an IMAP stream so a hostile server cannot drive the parser into
/// a stack overflow or an out-of-memory. Reads are scanned; writes pass
/// straight through.
#[derive(Debug)]
pub(crate) struct Guarded<S> {
    inner: S,
    scan: Scan,
}

impl<S> Guarded<S> {
    pub(crate) fn new(inner: S, max_response: usize) -> Self {
        Self {
            inner,
            scan: Scan::new(max_response),
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Guarded<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        std::task::ready!(Pin::new(&mut self.inner).poll_read(cx, buf))?;
        let fresh = buf.filled()[before..].to_vec();
        self.scan.feed(&fresh)?;
        Poll::Ready(Ok(()))
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Guarded<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fed(max: usize, chunks: &[&[u8]]) -> io::Result<()> {
        let mut scan = Scan::new(max);
        for c in chunks {
            scan.feed(c)?;
        }
        Ok(())
    }

    #[test]
    fn deep_nesting_trips_whatever_the_chunking() {
        let deep: Vec<u8> = std::iter::repeat_n(b'(', 500).collect();
        assert!(fed(1 << 20, &[b"* 1 FETCH (BODYSTRUCTURE ", &deep]).is_err());
        // Split one byte at a time: state carries across chunks.
        let one_by_one: Vec<Vec<u8>> = deep.iter().map(|b| vec![*b]).collect();
        let mut scan = Scan::new(1 << 20);
        let mut tripped = false;
        for b in &one_by_one {
            if scan.feed(b).is_err() {
                tripped = true;
                break;
            }
        }
        assert!(tripped);
    }

    #[test]
    fn a_balanced_realistic_structure_passes() {
        let line = b"* 1 FETCH (UID 3 BODYSTRUCTURE ((\"text\" \"plain\" (\"charset\" \"utf-8\") \
            NIL NIL \"7bit\" 120 4 NIL NIL NIL)(\"text\" \"html\" (\"charset\" \"utf-8\") NIL NIL \
            \"base64\" 400 6 NIL NIL NIL) \"alternative\" NIL NIL NIL))\r\n";
        assert!(fed(1 << 20, &[line]).is_ok());
    }

    #[test]
    fn parentheses_inside_a_quoted_string_do_not_count() {
        let mut line = b"* 1 FETCH (BODYSTRUCTURE (\"text\" \"plain\" (\"name\" \"".to_vec();
        line.extend(std::iter::repeat_n(b'(', 500));
        line.extend_from_slice(b"\") NIL NIL \"7bit\" 10 1 NIL NIL NIL))\r\n");
        assert!(fed(1 << 20, &[&line]).is_ok());
    }

    #[test]
    fn an_unterminated_quote_does_not_hide_the_next_response() {
        // A greeting with an unterminated quote, then a CRLF, then a line
        // of runaway nesting: the quote must not swallow it.
        let mut chunks = b"* OK \"unterminated\r\n* 1 FETCH (BODYSTRUCTURE ".to_vec();
        chunks.extend(std::iter::repeat_n(b'(', 500));
        assert!(fed(1 << 20, &[&chunks]).is_err());
    }

    #[test]
    fn parentheses_inside_a_literal_body_do_not_count() {
        // A 600-byte literal of all '(' is opaque content, not structure.
        let body: Vec<u8> = std::iter::repeat_n(b'(', 600).collect();
        let mut line = b"* 1 FETCH (UID 1 BODY[] {600}\r\n".to_vec();
        line.extend_from_slice(&body);
        line.extend_from_slice(b")\r\n");
        assert!(fed(1 << 20, &[&line]).is_ok());
    }

    #[test]
    fn an_announced_oversized_literal_trips_at_once() {
        assert!(fed(64 * 1024, &[b"* 1 FETCH (UID 1 BODY[] {5000000}\r\n"]).is_err());
    }

    /// The whole point: a hostile greeting of runaway nesting, parsed by
    /// a real `async-imap` client through the guard, returns an error
    /// instead of overflowing the task's stack and aborting the process.
    #[tokio::test]
    async fn a_hostile_greeting_errors_instead_of_overflowing_the_stack() {
        use tokio::io::AsyncWriteExt;
        let (mut server, client) = tokio::io::duplex(1 << 16);
        let mut payload = b"* 1 FETCH (BODYSTRUCTURE ".to_vec();
        payload.extend(std::iter::repeat_n(b'(', 5000));
        tokio::spawn(async move {
            let _ = server.write_all(&payload).await;
            // Hold the connection open: the guard trips long before EOF.
            std::future::pending::<()>().await;
        });
        let cap = crate::services::mail::imap::COPY_RESPONSE_MAX;
        let mut imap = async_imap::Client::new(Guarded::new(client, cap));
        assert!(imap.read_response().await.is_err());
    }

    #[test]
    fn the_byte_cap_is_per_response_not_per_session() {
        // Two responses, each under the cap, together over it: fine.
        let big: Vec<u8> = std::iter::repeat_n(b'x', 40_000).collect();
        let mut one = b"* 1 FETCH (UID 1 BODY[] {40000}\r\n".to_vec();
        one.extend_from_slice(&big);
        one.extend_from_slice(b")\r\n");
        let two = one.clone();
        assert!(fed(64 * 1024, &[&one, &two]).is_ok());
    }
}
