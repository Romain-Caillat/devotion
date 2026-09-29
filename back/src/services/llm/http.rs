//! What the two HTTP providers share: the client, error mapping, and
//! turning a streamed response into engine events.
//!
//! The provider address is typed by the owner and may be on the LAN or
//! on this machine (Ollama, LM Studio): unlike link previews and
//! calendar subscriptions (`outbound_http`), private addresses are
//! allowed on purpose. What still holds: no redirect is followed (the
//! key must never ride to another host), proxies from the environment
//! are ignored, no total timeout on the client (it would cut a long
//! answer; the engine times the stream itself).

use std::collections::VecDeque;
use std::time::Duration;

use futures_util::StreamExt;

use super::sse::{SseDecoder, SseEvent};
use super::types::{ChatEvent, EventStream, LlmError, LlmErrorCode};

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// A probe (the models list) answers quickly or not at all.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(15);

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .connect_timeout(CONNECT_TIMEOUT)
        .user_agent(concat!("Devotion/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("static reqwest client configuration")
}

/// `base` without its trailing slashes, then `path`.
pub fn join(base: &str, path: &str) -> String {
    format!("{}{}", base.trim_end_matches('/'), path)
}

/// A transport failure. The error's text can hold the address (never
/// the key: it travels in a header), so it goes to `detail` only.
pub fn send_error(e: reqwest::Error) -> LlmError {
    if e.is_timeout() {
        LlmError::new(LlmErrorCode::Timeout, "provider did not answer in time")
    } else {
        LlmError::new(
            LlmErrorCode::Unreachable,
            format!("provider unreachable: {e}"),
        )
    }
}

/// A refused request, by status only: the upstream body is never
/// kept (it may echo the prompt).
pub fn status_error(status: reqwest::StatusCode) -> LlmError {
    match status.as_u16() {
        401 | 403 => LlmError::new(
            LlmErrorCode::AuthFailed,
            format!("provider refused the key ({status})"),
        ),
        _ => LlmError::new(
            LlmErrorCode::ProviderError,
            format!("provider answered {status}"),
        ),
    }
}

pub fn unreadable(what: &str) -> LlmError {
    LlmError::new(
        LlmErrorCode::ProviderError,
        format!("unreadable provider stream: {what}"),
    )
}

/// One provider's reading of its SSE events.
pub trait WireParser: Send + 'static {
    fn on_event(&mut self, event: SseEvent) -> Result<Vec<ChatEvent>, LlmError>;
    /// The body ended. Must yield the final `Done`, or an error when the
    /// stream stopped before the provider said it was finished.
    fn on_end(&mut self) -> Result<Vec<ChatEvent>, LlmError>;
}

/// Feed raw byte chunks through the SSE decoder and `parser`. Stops at
/// the first `Done` or error.
pub fn parse_stream<S, E, P>(bytes: S, parser: P) -> EventStream
where
    S: futures_util::Stream<Item = Result<axum::body::Bytes, E>> + Send + 'static,
    E: Into<LlmError>,
    P: WireParser,
{
    struct State<S: ?Sized, P> {
        bytes: std::pin::Pin<Box<S>>,
        decoder: SseDecoder,
        parser: P,
        pending: VecDeque<Result<ChatEvent, LlmError>>,
        finished: bool,
    }
    let state = State {
        bytes: Box::pin(bytes),
        decoder: SseDecoder::default(),
        parser,
        pending: VecDeque::new(),
        finished: false,
    };
    let stream = futures_util::stream::unfold(state, |mut st| async move {
        loop {
            if let Some(item) = st.pending.pop_front() {
                if matches!(item, Ok(ChatEvent::Done { .. }) | Err(_)) {
                    st.pending.clear();
                    st.finished = true;
                }
                return Some((item, st));
            }
            if st.finished {
                return None;
            }
            match st.bytes.next().await {
                Some(Ok(chunk)) => match st.decoder.feed(&chunk) {
                    Ok(events) => {
                        for ev in events {
                            match st.parser.on_event(ev) {
                                Ok(out) => st.pending.extend(out.into_iter().map(Ok)),
                                Err(e) => {
                                    st.pending.push_back(Err(e));
                                    break;
                                }
                            }
                        }
                    }
                    Err(_) => st.pending.push_back(Err(unreadable("line too long"))),
                },
                Some(Err(e)) => st.pending.push_back(Err(e.into())),
                None => {
                    let mut failed = false;
                    for ev in st.decoder.finish() {
                        match st.parser.on_event(ev) {
                            Ok(out) => st.pending.extend(out.into_iter().map(Ok)),
                            Err(e) => {
                                st.pending.push_back(Err(e));
                                failed = true;
                                break;
                            }
                        }
                    }
                    if !failed {
                        match st.parser.on_end() {
                            Ok(out) => st.pending.extend(out.into_iter().map(Ok)),
                            Err(e) => st.pending.push_back(Err(e)),
                        }
                    }
                    if st.pending.is_empty() {
                        return None;
                    }
                }
            }
        }
    });
    Box::pin(stream)
}

impl From<reqwest::Error> for LlmError {
    fn from(e: reqwest::Error) -> Self {
        send_error(e)
    }
}

/// Send `req` and hand back the streamed body as events.
pub async fn send_streaming<P: WireParser>(
    req: reqwest::RequestBuilder,
    parser: P,
) -> Result<EventStream, LlmError> {
    let resp = req.send().await.map_err(send_error)?;
    if !resp.status().is_success() {
        return Err(status_error(resp.status()));
    }
    Ok(parse_stream(resp.bytes_stream(), parser))
}

/// A probe: the request must answer 2xx in time.
pub async fn probe(req: reqwest::RequestBuilder) -> Result<(), LlmError> {
    let resp = req
        .timeout(PROBE_TIMEOUT)
        .send()
        .await
        .map_err(send_error)?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(status_error(resp.status()))
    }
}
