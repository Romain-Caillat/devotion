//! A minimal server-sent events decoder for provider streams (both
//! OpenAI-compatible servers and Anthropic stream SSE). Bytes in, one
//! `(event, data)` per blank-line-terminated block out.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

/// Largest pending line before the stream is refused: a provider that
/// never ends a line must not grow memory without bound.
pub const MAX_PENDING: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineTooLong;

#[derive(Default)]
pub struct SseDecoder {
    // Bytes, not text: a chunk may end inside a multi-byte character.
    buf: Vec<u8>,
    event: Option<String>,
    data: Vec<String>,
}

impl SseDecoder {
    /// Feed a chunk; returns the events it completed. `Err` when the
    /// pending line outgrew `MAX_PENDING`.
    pub fn feed(&mut self, chunk: &[u8]) -> Result<Vec<SseEvent>, LineTooLong> {
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some(pos) = self.buf.iter().position(|&b| b == b'\n') {
            let raw: Vec<u8> = self.buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&raw);
            self.line(line.trim_end_matches(['\n', '\r']), &mut out);
        }
        if self.buf.len() > MAX_PENDING {
            return Err(LineTooLong);
        }
        Ok(out)
    }

    /// End of stream: a last block without its blank line still counts.
    pub fn finish(&mut self) -> Vec<SseEvent> {
        let mut out = Vec::new();
        let rest = std::mem::take(&mut self.buf);
        if !rest.is_empty() {
            let line = String::from_utf8_lossy(&rest).into_owned();
            self.line(line.trim_end_matches('\r'), &mut out);
        }
        self.line("", &mut out);
        out
    }

    fn line(&mut self, line: &str, out: &mut Vec<SseEvent>) {
        if line.is_empty() {
            if !self.data.is_empty() {
                out.push(SseEvent {
                    event: self.event.take(),
                    data: self.data.join("\n"),
                });
                self.data.clear();
            }
            self.event = None;
            return;
        }
        if line.starts_with(':') {
            return;
        }
        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };
        match field {
            "event" => self.event = Some(value.to_string()),
            "data" => self.data.push(value.to_string()),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_split_across_chunks_come_out_whole() {
        let mut d = SseDecoder::default();
        assert!(d.feed(b"event: ping\ndata: {\"a\"").unwrap().is_empty());
        // "é" split between two chunks.
        assert!(d.feed(b":\"\xc3").unwrap().is_empty());
        let out = d.feed(b"\xa9\"}\r\n\r\n: comment\ndata: x\n").unwrap();
        assert_eq!(
            out,
            vec![SseEvent {
                event: Some("ping".into()),
                data: "{\"a\":\"é\"}".into()
            }]
        );
        assert_eq!(
            d.finish(),
            vec![SseEvent {
                event: None,
                data: "x".into()
            }]
        );
    }
}
