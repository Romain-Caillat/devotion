//! A fake IMAP mailbox in memory, over real TLS (feature `fake-imap`:
//! the tests and the `fake_mailbox` example only, never a release
//! build).
//!
//! It speaks just enough IMAP4rev1 for the copy: LOGIN, CAPABILITY,
//! LIST (with `\Sent`), EXAMINE, UID SEARCH (`UID n:*`, `SINCE`), UID
//! FETCH (UID, RFC822.SIZE, INTERNALDATE, BODYSTRUCTURE, BODY.PEEK[…]
//! with partial ranges), NOOP and LOGOUT. Every command line is recorded
//! (LOGIN arguments redacted) so a test can assert that nothing that
//! writes was ever sent; anything else is answered NO or BAD. APPEND
//! (and `UID SEARCH HEADER`) for the mailbox that plays iCloud, only
//! once a test turns it on (`accept_appends`).
//!
//! The certificate is issued at start by a throwaway authority for
//! `localhost` and `127.0.0.1`; the server trusts that authority only
//! through `MailConfig::dev_roots` (loopback, private addresses
//! allowed).

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, NaiveDate, Utc};
use mail_parser::{MessageParser, MimeHeaders, PartType};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

#[derive(Clone)]
struct FakeMessage {
    uid: u32,
    internal: DateTime<Utc>,
    raw: Vec<u8>,
    /// A raw BODYSTRUCTURE to answer with instead of the one computed
    /// from `raw`, so a test can reproduce a server that returns, say,
    /// non-UTF-8 bytes in a field the client cannot parse.
    structure: Option<Vec<u8>>,
    /// `\Seen`: read in the real mailbox (set by a test, never by a
    /// command: the fake refuses every write).
    seen: bool,
}

struct FakeFolder {
    name: String,
    sent: bool,
    uidvalidity: u32,
    next_uid: u32,
    messages: Vec<FakeMessage>,
}

/// What the fake does with an APPEND.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Appends {
    Refuse,
    Accept,
    /// Store the next one, then close without answering (a lost answer).
    AcceptThenDrop,
}

struct State {
    username: String,
    password: String,
    folders: Vec<FakeFolder>,
    commands: Vec<String>,
    appends: Appends,
}

/// A running fake mailbox. It stops when the process does.
#[derive(Clone)]
pub struct FakeMailbox {
    state: Arc<Mutex<State>>,
    addr: SocketAddr,
    ca: CertificateDer<'static>,
    ca_pem: String,
}

/// Command verbs that would change a real mailbox.
pub const WRITE_COMMANDS: &[&str] = &[
    "SELECT",
    "STORE",
    "EXPUNGE",
    "MOVE",
    "COPY",
    "APPEND",
    "DELETE",
    "CREATE",
    "RENAME",
    "SUBSCRIBE",
    "UNSUBSCRIBE",
];

impl FakeMailbox {
    /// Listen on `127.0.0.1` at a free port, with an empty `INBOX` and
    /// an empty `Sent` folder marked `\Sent`.
    pub async fn start(username: &str, password: &str) -> std::io::Result<Self> {
        Self::start_on("127.0.0.1:0".parse().expect("address"), username, password).await
    }

    pub async fn start_on(
        addr: SocketAddr,
        username: &str,
        password: &str,
    ) -> std::io::Result<Self> {
        Self::start_with(addr, username, password, &Identity::generate()).await
    }

    /// Serve with a given certificate (the example keeps one on disk, so
    /// the server's trusted authority survives a restart of the fake).
    pub async fn start_with(
        addr: SocketAddr,
        username: &str,
        password: &str,
        identity: &Identity,
    ) -> std::io::Result<Self> {
        let (ca, ca_pem) = (identity.ca_der.clone(), identity.ca_pem.clone());
        #[allow(deprecated)] // ring provider, see `net::tls_config`
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(std::io::Error::other)?
        .with_no_client_auth()
        .with_single_cert(
            vec![identity.cert_der.clone()],
            identity.key_der.clone_key(),
        )
        .map_err(std::io::Error::other)?;
        let acceptor = TlsAcceptor::from(Arc::new(config));
        let listener = TcpListener::bind(addr).await?;
        let addr = listener.local_addr()?;
        let state = Arc::new(Mutex::new(State {
            username: username.to_string(),
            password: password.to_string(),
            folders: vec![
                FakeFolder {
                    name: "INBOX".into(),
                    sent: false,
                    uidvalidity: 1,
                    next_uid: 1,
                    messages: Vec::new(),
                },
                FakeFolder {
                    name: "Sent".into(),
                    sent: true,
                    uidvalidity: 1,
                    next_uid: 1,
                    messages: Vec::new(),
                },
            ],
            commands: Vec::new(),
            appends: Appends::Refuse,
        }));
        let served = state.clone();
        tokio::spawn(async move {
            loop {
                let Ok((tcp, _)) = listener.accept().await else {
                    return;
                };
                let (acceptor, state) = (acceptor.clone(), served.clone());
                tokio::spawn(async move {
                    if let Ok(tls) = acceptor.accept(tcp).await {
                        let _ = serve(tls, state).await;
                    }
                });
            }
        });
        Ok(Self {
            state,
            addr,
            ca,
            ca_pem,
        })
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// The authority that issued the server's certificate.
    pub fn ca_der(&self) -> CertificateDer<'static> {
        self.ca.clone()
    }

    pub fn ca_pem(&self) -> String {
        self.ca_pem.clone()
    }

    /// Put a message in a folder (`INBOX`, `Sent`, or one added); its UID.
    pub fn deliver(&self, folder: &str, raw: impl Into<Vec<u8>>, internal: DateTime<Utc>) -> u32 {
        let mut s = self.state.lock().expect("fake state");
        let f = s
            .folders
            .iter_mut()
            .find(|f| f.name == folder)
            .expect("no such fake folder");
        let uid = f.next_uid;
        f.next_uid += 1;
        f.messages.push(FakeMessage {
            uid,
            internal,
            raw: raw.into(),
            structure: None,
            seen: false,
        });
        uid
    }

    /// capture/send-mails — accept APPEND, as a mailbox Devotion files
    /// its sent mails in (iCloud) must. Refused by default.
    pub fn accept_appends(&self, accept: bool) {
        self.state.lock().expect("fake state").appends = if accept {
            Appends::Accept
        } else {
            Appends::Refuse
        };
    }

    /// Store the next APPEND, then close the connection without the
    /// answer.
    pub fn drop_next_append_answer(&self) {
        self.state.lock().expect("fake state").appends = Appends::AcceptThenDrop;
    }

    /// A folder's messages: raw bytes and whether read.
    pub fn messages(&self, folder: &str) -> Vec<(Vec<u8>, bool)> {
        let s = self.state.lock().expect("fake state");
        s.folders
            .iter()
            .find(|f| f.name == folder)
            .map(|f| f.messages.iter().map(|m| (m.raw.clone(), m.seen)).collect())
            .unwrap_or_default()
    }

    /// Mark a message read or unread "in the real mailbox", as another
    /// client would.
    pub fn set_seen(&self, folder: &str, uid: u32, seen: bool) {
        let mut s = self.state.lock().expect("fake state");
        if let Some(m) = s
            .folders
            .iter_mut()
            .find(|f| f.name == folder)
            .and_then(|f| f.messages.iter_mut().find(|m| m.uid == uid))
        {
            m.seen = seen;
        }
    }

    /// Answer a given UID's BODYSTRUCTURE with these raw bytes, verbatim
    /// (the bytes after `BODYSTRUCTURE `), to exercise a server reply the
    /// client's parser rejects.
    pub fn set_structure(&self, folder: &str, uid: u32, raw_structure: impl Into<Vec<u8>>) {
        let mut s = self.state.lock().expect("fake state");
        let f = s
            .folders
            .iter_mut()
            .find(|f| f.name == folder)
            .expect("no such fake folder");
        let m = f
            .messages
            .iter_mut()
            .find(|m| m.uid == uid)
            .expect("no such fake message");
        m.structure = Some(raw_structure.into());
    }

    /// The server lost its UIDs: a new UIDVALIDITY, every message
    /// renumbered from 1 (what a rebuilt mail store does).
    pub fn renumber(&self, folder: &str, uidvalidity: u32) {
        let mut s = self.state.lock().expect("fake state");
        let f = s
            .folders
            .iter_mut()
            .find(|f| f.name == folder)
            .expect("no such fake folder");
        f.uidvalidity = uidvalidity;
        for (i, m) in f.messages.iter_mut().enumerate() {
            m.uid = i as u32 + 1;
        }
        f.next_uid = f.messages.len() as u32 + 1;
    }

    /// Rename the sent folder and drop its `\Sent` mark, to exercise the
    /// lookup by usual names.
    pub fn rename_sent(&self, name: &str, marked: bool) {
        let mut s = self.state.lock().expect("fake state");
        if let Some(f) = s.folders.iter_mut().find(|f| f.sent || f.name == "Sent") {
            f.name = name.to_string();
            f.sent = marked;
        }
    }

    /// The account's password changed (revoked app password).
    pub fn set_password(&self, password: &str) {
        self.state.lock().expect("fake state").password = password.to_string();
    }

    /// Every command line received so far (LOGIN arguments redacted).
    pub fn commands(&self) -> Vec<String> {
        self.state.lock().expect("fake state").commands.clone()
    }

    /// Commands that would have changed the mailbox, or fetched a body
    /// in a way that marks it read.
    pub fn writes(&self) -> Vec<String> {
        self.commands()
            .into_iter()
            .filter(|line| {
                let upper = line.to_ascii_uppercase();
                let mut words = upper.split_whitespace().skip(1);
                let verb = match words.next() {
                    Some("UID") => words.next().unwrap_or(""),
                    Some(v) => v,
                    None => "",
                };
                WRITE_COMMANDS.contains(&verb)
                    || (verb == "FETCH"
                        && (upper.contains("BODY[")
                            || upper.contains("RFC822)")
                            || upper.contains("RFC822 ")
                            || upper.contains("RFC822.TEXT")))
            })
            .collect()
    }
}

/// The fake's certificate for `localhost` and `127.0.0.1`, and the
/// throwaway authority that issued it.
pub struct Identity {
    pub ca_der: CertificateDer<'static>,
    pub ca_pem: String,
    cert_der: CertificateDer<'static>,
    cert_pem: String,
    key_der: PrivateKeyDer<'static>,
    key_pem: String,
}

const CA_FILE: &str = "fake-mailbox-ca.pem";
const CERT_FILE: &str = "fake-mailbox-cert.pem";
const KEY_FILE: &str = "fake-mailbox-key.pem";

impl Identity {
    pub fn generate() -> Self {
        use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair};
        let ca_key = KeyPair::generate().expect("ca key");
        let mut ca_params = CertificateParams::new(Vec::<String>::new()).expect("ca params");
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca_params
            .distinguished_name
            .push(DnType::CommonName, "Devotion fake mailbox CA");
        let ca_cert = ca_params.self_signed(&ca_key).expect("ca cert");
        let issuer = Issuer::new(ca_params, ca_key);
        let leaf_key = KeyPair::generate().expect("leaf key");
        let mut leaf_params =
            CertificateParams::new(vec!["localhost".to_string(), "127.0.0.1".to_string()])
                .expect("leaf params");
        leaf_params
            .distinguished_name
            .push(DnType::CommonName, "localhost");
        let leaf = leaf_params
            .signed_by(&leaf_key, &issuer)
            .expect("leaf cert");
        Self {
            ca_der: ca_cert.der().clone(),
            ca_pem: ca_cert.pem(),
            cert_der: leaf.der().clone(),
            cert_pem: leaf.pem(),
            key_der: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der())),
            key_pem: leaf_key.serialize_pem(),
        }
    }

    /// The identity saved in `dir` by `save`, if all three files are
    /// there and readable.
    pub fn load(dir: &std::path::Path) -> Option<Self> {
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
        let (ca_pem, cert_pem, key_pem) = (read(CA_FILE)?, read(CERT_FILE)?, read(KEY_FILE)?);
        let first_cert = |pem: &str| {
            rustls_pemfile::certs(&mut pem.as_bytes())
                .next()
                .and_then(Result::ok)
        };
        Some(Self {
            ca_der: first_cert(&ca_pem)?,
            cert_der: first_cert(&cert_pem)?,
            key_der: rustls_pemfile::private_key(&mut key_pem.as_bytes()).ok()??,
            ca_pem,
            cert_pem,
            key_pem,
        })
    }

    /// Write the three PEM files into `dir`; the authority's path.
    pub fn save(&self, dir: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join(CERT_FILE), &self.cert_pem)?;
        std::fs::write(dir.join(KEY_FILE), &self.key_pem)?;
        std::fs::write(dir.join(CA_FILE), &self.ca_pem)?;
        Ok(dir.join(CA_FILE))
    }
}

// ------------------------------------------------------------- protocol

/// Split an IMAP argument list into atoms, quoted strings and
/// parenthesised groups (kept whole).
fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            ' ' => i += 1,
            '"' => {
                let mut t = String::new();
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        i += 1;
                    }
                    t.push(chars[i]);
                    i += 1;
                }
                i += 1;
                out.push(t);
            }
            '(' => {
                let mut depth = 0;
                let start = i;
                while i < chars.len() {
                    match chars[i] {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                i += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
                out.push(chars[start..i].iter().collect());
            }
            _ => {
                let start = i;
                // An atom may carry a bracketed section: BODY.PEEK[1 2].
                let mut in_brackets = false;
                while i < chars.len() && (in_brackets || chars[i] != ' ') {
                    match chars[i] {
                        '[' => in_brackets = true,
                        ']' => in_brackets = false,
                        _ => {}
                    }
                    i += 1;
                }
                out.push(chars[start..i].iter().collect());
            }
        }
    }
    out
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// UIDs of a set (`1,3:5,7:*`) present in the folder.
fn uid_set(set: &str, uids: &[u32]) -> Vec<u32> {
    let max = uids.iter().copied().max().unwrap_or(0);
    let value = |s: &str| {
        if s == "*" {
            Some(max)
        } else {
            s.parse::<u32>().ok()
        }
    };
    let mut wanted = Vec::new();
    for piece in set.split(',') {
        match piece.split_once(':') {
            Some((a, b)) => {
                if let (Some(a), Some(b)) = (value(a), value(b)) {
                    let (lo, hi) = (a.min(b), a.max(b));
                    wanted.extend(uids.iter().copied().filter(|u| *u >= lo && *u <= hi));
                }
            }
            None => {
                if let Some(v) = value(piece) {
                    wanted.extend(uids.iter().copied().filter(|u| *u == v));
                }
            }
        }
    }
    wanted.sort_unstable();
    wanted.dedup();
    wanted
}

fn param_list(params: Vec<(String, String)>) -> String {
    if params.is_empty() {
        "NIL".into()
    } else {
        let inner: Vec<String> = params
            .iter()
            .flat_map(|(k, v)| [quote(k), quote(v)])
            .collect();
        format!("({})", inner.join(" "))
    }
}

fn structure(msg: &mail_parser::Message<'_>, raw: &[u8], part_id: usize) -> String {
    let part = &msg.parts[part_id];
    let ct = part.content_type();
    let (ty, sub) = ct.map_or(("text".to_string(), "plain".to_string()), |c| {
        (
            c.ctype().to_ascii_lowercase(),
            c.subtype().unwrap_or("plain").to_ascii_lowercase(),
        )
    });
    if let PartType::Multipart(children) = &part.body {
        let inner: String = children
            .iter()
            .map(|c| structure(msg, raw, *c as usize))
            .collect();
        return format!("({inner} {})", quote(&sub));
    }
    let mut params = Vec::new();
    if let Some(attrs) = ct.and_then(|c| c.attributes()) {
        for a in attrs {
            params.push((a.name.to_string(), a.value.to_string()));
        }
    }
    let body = &raw[part.offset_body as usize..(part.offset_end as usize).min(raw.len())];
    let encoding = part
        .content_transfer_encoding()
        .unwrap_or("7bit")
        .to_ascii_lowercase();
    let disposition = match part.content_disposition() {
        Some(d) => {
            let mut dp = Vec::new();
            if let Some(attrs) = d.attributes() {
                for a in attrs {
                    dp.push((a.name.to_string(), a.value.to_string()));
                }
            }
            format!("({} {})", quote(d.ctype()), param_list(dp))
        }
        None => "NIL".into(),
    };
    let lines = if ty == "text" {
        format!(" {}", body.iter().filter(|b| **b == b'\n').count())
    } else {
        String::new()
    };
    // body-fld-id: the Content-ID, angle brackets included, as servers
    // give it.
    let id = part
        .content_id()
        .map_or_else(|| "NIL".to_string(), |c| quote(&format!("<{c}>")));
    format!(
        "({} {} {} {id} NIL {} {}{lines} NIL {disposition} NIL)",
        quote(&ty),
        quote(&sub),
        param_list(params),
        quote(&encoding),
        body.len()
    )
}

/// The raw (still encoded) body of part `path`.
fn section_body<'a>(msg: &mail_parser::Message<'_>, raw: &'a [u8], path: &[u32]) -> &'a [u8] {
    let mut id = 0usize;
    for (depth, n) in path.iter().enumerate() {
        match &msg.parts[id].body {
            PartType::Multipart(children) => match children.get(*n as usize - 1) {
                Some(c) => id = *c as usize,
                None => return b"",
            },
            _ if depth == 0 && *n == 1 => {}
            _ => return b"",
        }
    }
    let part = &msg.parts[id];
    &raw[part.offset_body as usize..(part.offset_end as usize).min(raw.len())]
}

fn literal(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(format!("{{{}}}\r\n", bytes.len()).as_bytes());
    out.extend_from_slice(bytes);
}

fn fetch_one(seq: usize, m: &FakeMessage, items: &[String]) -> Vec<u8> {
    let parser = MessageParser::default();
    let parsed = parser.parse(&m.raw);
    let mut out = format!("* {seq} FETCH (UID {}", m.uid).into_bytes();
    for item in items {
        let upper = item.to_ascii_uppercase();
        if upper == "UID" {
            continue;
        }
        out.push(b' ');
        if upper == "RFC822.SIZE" {
            out.extend_from_slice(format!("RFC822.SIZE {}", m.raw.len()).as_bytes());
        } else if upper == "FLAGS" {
            out.extend_from_slice(if m.seen {
                b"FLAGS (\\Seen)"
            } else {
                b"FLAGS ()"
            });
        } else if upper == "INTERNALDATE" {
            out.extend_from_slice(
                format!(
                    "INTERNALDATE \"{}\"",
                    m.internal.format("%d-%b-%Y %H:%M:%S +0000")
                )
                .as_bytes(),
            );
        } else if upper == "BODYSTRUCTURE" {
            out.extend_from_slice(b"BODYSTRUCTURE ");
            match &m.structure {
                Some(raw) => out.extend_from_slice(raw),
                None => {
                    let s = parsed
                        .as_ref()
                        .map(|p| structure(p, &m.raw, 0))
                        .unwrap_or_else(|| "(\"text\" \"plain\" NIL NIL NIL \"7bit\" 0 0)".into());
                    out.extend_from_slice(s.as_bytes());
                }
            }
        } else if let Some(rest) = upper
            .strip_prefix("BODY.PEEK[")
            .or_else(|| upper.strip_prefix("BODY["))
        {
            let (section, partial) = rest.split_once(']').unwrap_or((rest, ""));
            let full: &[u8] = &m.raw;
            let bytes: &[u8] = match section {
                "" => full,
                "HEADER" => {
                    let end = parsed
                        .as_ref()
                        .map_or(full.len(), |p| p.parts[0].offset_body as usize);
                    &full[..end.min(full.len())]
                }
                path => {
                    let nums: Vec<u32> = path.split('.').filter_map(|n| n.parse().ok()).collect();
                    match parsed.as_ref() {
                        Some(p) if !nums.is_empty() => section_body(p, full, &nums),
                        _ => b"",
                    }
                }
            };
            let (label, bytes) = match partial
                .strip_prefix('<')
                .and_then(|p| p.strip_suffix('>'))
                .and_then(|p| p.split_once('.'))
                .and_then(|(o, n)| Some((o.parse::<usize>().ok()?, n.parse::<usize>().ok()?)))
            {
                Some((origin, len)) => {
                    let start = origin.min(bytes.len());
                    let end = (start + len).min(bytes.len());
                    (format!("BODY[{section}]<{origin}> "), &bytes[start..end])
                }
                None => (format!("BODY[{section}] "), bytes),
            };
            out.extend_from_slice(label.as_bytes());
            literal(&mut out, bytes);
        } else {
            out.pop();
        }
    }
    out.extend_from_slice(b")\r\n");
    out
}

fn since(arg: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(arg, "%d-%b-%Y").ok()
}

async fn serve<S>(stream: S, state: Arc<Mutex<State>>) -> std::io::Result<()>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let (reader, mut writer) = tokio::io::split(stream);
    let mut reader = BufReader::new(reader);
    writer
        .write_all(b"* OK [CAPABILITY IMAP4rev1 SPECIAL-USE] Fake mailbox ready\r\n")
        .await?;
    let mut logged_in = false;
    let mut selected: Option<String> = None;
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line).await? == 0 {
            return Ok(());
        }
        let text = line.trim_end_matches(['\r', '\n']).to_string();
        let mut split = text.splitn(3, ' ');
        let tag = split.next().unwrap_or("*").to_string();
        let verb = split.next().unwrap_or("").to_ascii_uppercase();
        let args = split.next().unwrap_or("").to_string();
        {
            let mut s = state.lock().expect("fake state");
            let logged = if verb == "LOGIN" {
                format!("{tag} LOGIN <redacted>")
            } else {
                text.clone()
            };
            s.commands.push(logged);
        }
        let reply: Vec<u8> = match verb.as_str() {
            "CAPABILITY" => {
                format!("* CAPABILITY IMAP4rev1 SPECIAL-USE\r\n{tag} OK CAPABILITY completed\r\n")
                    .into_bytes()
            }
            "NOOP" => format!("{tag} OK NOOP completed\r\n").into_bytes(),
            "LOGOUT" => {
                writer
                    .write_all(format!("* BYE bye\r\n{tag} OK LOGOUT completed\r\n").as_bytes())
                    .await?;
                let _ = writer.shutdown().await;
                return Ok(());
            }
            "LOGIN" => {
                let t = tokens(&args);
                let s = state.lock().expect("fake state");
                if t.len() == 2 && t[0] == s.username && t[1] == s.password {
                    logged_in = true;
                    format!("{tag} OK [CAPABILITY IMAP4rev1 SPECIAL-USE] Logged in\r\n")
                        .into_bytes()
                } else {
                    // Like Gmail, the refusal names the account: the
                    // client must not keep the server's text.
                    format!(
                        "{tag} NO [AUTHENTICATIONFAILED] Invalid credentials for {}\r\n",
                        t.first().map_or("", String::as_str)
                    )
                    .into_bytes()
                }
            }
            _ if !logged_in => format!("{tag} BAD Log in first\r\n").into_bytes(),
            "LIST" => {
                let s = state.lock().expect("fake state");
                let mut out = String::new();
                for f in &s.folders {
                    let attrs = if f.sent {
                        "\\HasNoChildren \\Sent"
                    } else {
                        "\\HasNoChildren"
                    };
                    out.push_str(&format!("* LIST ({attrs}) \"/\" {}\r\n", quote(&f.name)));
                }
                out.push_str(&format!("{tag} OK LIST completed\r\n"));
                out.into_bytes()
            }
            "EXAMINE" => {
                let name = tokens(&args).into_iter().next().unwrap_or_default();
                let s = state.lock().expect("fake state");
                match s
                    .folders
                    .iter()
                    .find(|f| f.name.eq_ignore_ascii_case(&name))
                {
                    Some(f) => {
                        selected = Some(f.name.clone());
                        format!(
                            "* FLAGS (\\Answered \\Flagged \\Deleted \\Seen \\Draft)\r\n\
                             * {} EXISTS\r\n* 0 RECENT\r\n\
                             * OK [UIDVALIDITY {}] UIDs valid\r\n\
                             * OK [UIDNEXT {}] Predicted next UID\r\n\
                             {tag} OK [READ-ONLY] EXAMINE completed\r\n",
                            f.messages.len(),
                            f.uidvalidity,
                            f.next_uid
                        )
                        .into_bytes()
                    }
                    None => format!("{tag} NO No such folder\r\n").into_bytes(),
                }
            }
            "UID" => {
                let mut parts = args.splitn(2, ' ');
                let sub = parts.next().unwrap_or("").to_ascii_uppercase();
                let rest = parts.next().unwrap_or("");
                let s = state.lock().expect("fake state");
                let folder = selected
                    .as_ref()
                    .and_then(|n| s.folders.iter().find(|f| &f.name == n));
                match (sub.as_str(), folder) {
                    (_, None) => format!("{tag} BAD No folder open\r\n").into_bytes(),
                    ("SEARCH", Some(f)) => {
                        let t = tokens(rest);
                        let all: Vec<u32> = f.messages.iter().map(|m| m.uid).collect();
                        let mut found = all.clone();
                        let mut i = 0;
                        while i < t.len() {
                            match t[i].to_ascii_uppercase().as_str() {
                                "UID" if i + 1 < t.len() => {
                                    let keep = uid_set(&t[i + 1], &all);
                                    found.retain(|u| keep.contains(u));
                                    i += 2;
                                }
                                "HEADER" if i + 2 < t.len() => {
                                    let (name, value) = (&t[i + 1], t[i + 2].to_ascii_lowercase());
                                    found.retain(|u| {
                                        f.messages.iter().any(|m| {
                                            m.uid == *u
                                                && MessageParser::default()
                                                    .parse_headers(&m.raw[..])
                                                    .and_then(|p| {
                                                        p.header_raw(name.as_str())
                                                            .map(str::to_ascii_lowercase)
                                                    })
                                                    .is_some_and(|v| v.contains(&value))
                                        })
                                    });
                                    i += 3;
                                }
                                "SINCE" if i + 1 < t.len() => {
                                    if let Some(d) = since(&t[i + 1]) {
                                        found.retain(|u| {
                                            f.messages.iter().any(|m| {
                                                m.uid == *u && m.internal.date_naive() >= d
                                            })
                                        });
                                    }
                                    i += 2;
                                }
                                _ => i += 1,
                            }
                        }
                        let list: Vec<String> = found.iter().map(u32::to_string).collect();
                        let sep = if list.is_empty() { "" } else { " " };
                        format!(
                            "* SEARCH{sep}{}\r\n{tag} OK SEARCH completed\r\n",
                            list.join(" ")
                        )
                        .into_bytes()
                    }
                    ("FETCH", Some(f)) => {
                        let mut words = rest.splitn(2, ' ');
                        let set = words.next().unwrap_or("");
                        let items = words.next().unwrap_or("");
                        let items =
                            tokens(items.trim().trim_start_matches('(').trim_end_matches(')'));
                        let all: Vec<u32> = f.messages.iter().map(|m| m.uid).collect();
                        let wanted = uid_set(set, &all);
                        let mut out = Vec::new();
                        for (i, m) in f.messages.iter().enumerate() {
                            if wanted.contains(&m.uid) {
                                out.extend(fetch_one(i + 1, m, &items));
                            }
                        }
                        out.extend_from_slice(format!("{tag} OK FETCH completed\r\n").as_bytes());
                        out
                    }
                    _ => format!("{tag} NO Not allowed on the fake mailbox\r\n").into_bytes(),
                }
            }
            "APPEND" => {
                let t = tokens(&args);
                let size = t
                    .last()
                    .and_then(|l| l.strip_prefix('{'))
                    .and_then(|l| l.strip_suffix('}'))
                    .and_then(|n| n.parse::<usize>().ok());
                let mode = state.lock().expect("fake state").appends;
                match (mode, size, t.first()) {
                    (Appends::Accept | Appends::AcceptThenDrop, Some(size), Some(folder)) => {
                        writer.write_all(b"+ Ready for literal data\r\n").await?;
                        writer.flush().await?;
                        let mut raw = vec![0; size];
                        reader.read_exact(&mut raw).await?;
                        let mut end = String::new();
                        reader.read_line(&mut end).await?;
                        let seen = t.iter().any(|x| x.eq_ignore_ascii_case("(\\Seen)"));
                        let internal = t
                            .get(2)
                            .and_then(|d| DateTime::parse_from_str(d, "%d-%b-%Y %H:%M:%S %z").ok())
                            .map_or_else(Utc::now, |d| d.with_timezone(&Utc));
                        let filed = {
                            let mut s = state.lock().expect("fake state");
                            if mode == Appends::AcceptThenDrop {
                                s.appends = Appends::Accept;
                            }
                            s.folders
                                .iter_mut()
                                .find(|f| f.name.eq_ignore_ascii_case(folder))
                                .map(|f| {
                                    let uid = f.next_uid;
                                    f.next_uid += 1;
                                    f.messages.push(FakeMessage {
                                        uid,
                                        internal,
                                        raw,
                                        structure: None,
                                        seen,
                                    });
                                    (f.uidvalidity, uid)
                                })
                        };
                        match filed {
                            Some(_) if mode == Appends::AcceptThenDrop => {
                                let _ = writer.shutdown().await;
                                return Ok(());
                            }
                            Some((validity, uid)) => format!(
                                "{tag} OK [APPENDUID {validity} {uid}] APPEND completed\r\n"
                            )
                            .into_bytes(),
                            None => format!("{tag} NO [TRYCREATE] No such folder\r\n").into_bytes(),
                        }
                    }
                    _ => format!("{tag} NO Not allowed on the fake mailbox\r\n").into_bytes(),
                }
            }
            _ => format!("{tag} NO Not allowed on the fake mailbox\r\n").into_bytes(),
        };
        writer.write_all(&reply).await?;
        writer.flush().await?;
    }
}

/// A plain message, for tests and the demo.
pub fn message(from: &str, to: &str, subject: &str, date: DateTime<Utc>, text: &str) -> Vec<u8> {
    format!(
        "From: {from}\r\nTo: {to}\r\nSubject: {subject}\r\nDate: {}\r\n\
         Message-ID: <{}@fake.devotion.test>\r\nMIME-Version: 1.0\r\n\
         Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n{text}\r\n",
        date.to_rfc2822(),
        uuid::Uuid::new_v4()
    )
    .into_bytes()
}

/// A message with a text part and one attachment of `attachment_len`
/// bytes (base64-encoded on the wire).
pub fn message_with_attachment(
    from: &str,
    to: &str,
    subject: &str,
    date: DateTime<Utc>,
    text: &str,
    file_name: &str,
    attachment_len: usize,
) -> Vec<u8> {
    use base64::Engine;
    let content: Vec<u8> = (0..attachment_len).map(|i| (i % 251) as u8).collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(content);
    let wrapped: Vec<&str> = encoded
        .as_bytes()
        .chunks(76)
        .map(|c| std::str::from_utf8(c).expect("base64 is ascii"))
        .collect();
    format!(
        "From: {from}\r\nTo: {to}\r\nSubject: {subject}\r\nDate: {}\r\n\
         Message-ID: <{}@fake.devotion.test>\r\nMIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"fake-boundary\"\r\n\r\n\
         --fake-boundary\r\nContent-Type: text/plain; charset=utf-8\r\n\
         Content-Transfer-Encoding: 8bit\r\n\r\n{text}\r\n\
         --fake-boundary\r\nContent-Type: application/pdf; name=\"{file_name}\"\r\n\
         Content-Disposition: attachment; filename=\"{file_name}\"\r\n\
         Content-Transfer-Encoding: base64\r\n\r\n{}\r\n--fake-boundary--\r\n",
        date.to_rfc2822(),
        uuid::Uuid::new_v4(),
        wrapped.join("\r\n")
    )
    .into_bytes()
}

// ------------------------------------------------ capture/send-mails

/// How the fake sending server opens: TLS from the first byte (Gmail,
/// 465) or in clear then STARTTLS (iCloud, 587).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmtpMode {
    Tls,
    StartTls,
}

/// Misbehaviours a test can ask for.
#[derive(Clone, Debug, Default)]
pub struct SmtpQuirks {
    /// STARTTLS mode: never offer STARTTLS.
    pub no_starttls: bool,
    /// STARTTLS mode: push a plaintext reply right after "220 go ahead",
    /// as a man in the middle would.
    pub inject_after_starttls: bool,
    /// Refuse this recipient (550).
    pub refuse_recipient: Option<String>,
    /// Close the connection after the message, without answering.
    pub drop_after_data: bool,
}

/// One message the fake accepted: envelope and DATA, unstuffed.
#[derive(Clone, Debug)]
pub struct SentMessage {
    pub from: String,
    pub to: Vec<String>,
    pub data: Vec<u8>,
}

type OnSent = Arc<dyn Fn(&SentMessage) + Send + Sync>;

struct SmtpState {
    username: String,
    password: String,
    mode: SmtpMode,
    quirks: SmtpQuirks,
    /// Every command line, AUTH payloads redacted.
    commands: Vec<String>,
    sent: Vec<SentMessage>,
    on_sent: Option<OnSent>,
}

/// A fake SMTP submission server in memory, over real TLS, for the tests
/// and the development example.
#[derive(Clone)]
pub struct FakeSmtp {
    state: Arc<Mutex<SmtpState>>,
    addr: SocketAddr,
    ca: CertificateDer<'static>,
}

impl FakeSmtp {
    pub async fn start(mode: SmtpMode, username: &str, password: &str) -> std::io::Result<Self> {
        Self::start_with(
            "127.0.0.1:0".parse().expect("address"),
            mode,
            username,
            password,
            &Identity::generate(),
        )
        .await
    }

    pub async fn start_with(
        addr: SocketAddr,
        mode: SmtpMode,
        username: &str,
        password: &str,
        identity: &Identity,
    ) -> std::io::Result<Self> {
        #[allow(deprecated)] // ring provider, see `net::tls_config`
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(std::io::Error::other)?
        .with_no_client_auth()
        .with_single_cert(
            vec![identity.cert_der.clone()],
            identity.key_der.clone_key(),
        )
        .map_err(std::io::Error::other)?;
        let acceptor = TlsAcceptor::from(Arc::new(config));
        let listener = TcpListener::bind(addr).await?;
        let addr = listener.local_addr()?;
        let state = Arc::new(Mutex::new(SmtpState {
            username: username.to_string(),
            password: password.to_string(),
            mode,
            quirks: SmtpQuirks::default(),
            commands: Vec::new(),
            sent: Vec::new(),
            on_sent: None,
        }));
        let shared = state.clone();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let (state, acceptor) = (shared.clone(), acceptor.clone());
                tokio::spawn(async move {
                    let _ = smtp_connection(tcp, acceptor, state).await;
                });
            }
        });
        Ok(Self {
            state,
            addr,
            ca: identity.ca_der.clone(),
        })
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    pub fn ca_der(&self) -> CertificateDer<'static> {
        self.ca.clone()
    }

    pub fn set_quirks(&self, quirks: SmtpQuirks) {
        self.state.lock().expect("fake smtp").quirks = quirks;
    }

    pub fn set_password(&self, password: &str) {
        self.state.lock().expect("fake smtp").password = password.to_string();
    }

    /// Called with each accepted message (the example files it in the
    /// fake mailbox's Sent folder, as Gmail does).
    pub fn on_sent(&self, f: impl Fn(&SentMessage) + Send + Sync + 'static) {
        self.state.lock().expect("fake smtp").on_sent = Some(Arc::new(f));
    }

    pub fn sent(&self) -> Vec<SentMessage> {
        self.state.lock().expect("fake smtp").sent.clone()
    }

    pub fn commands(&self) -> Vec<String> {
        self.state.lock().expect("fake smtp").commands.clone()
    }
}

enum SmtpNext {
    Done,
    Upgrade,
}

async fn smtp_connection(
    tcp: tokio::net::TcpStream,
    acceptor: TlsAcceptor,
    state: Arc<Mutex<SmtpState>>,
) -> std::io::Result<()> {
    let mode = state.lock().expect("fake smtp").mode;
    match mode {
        SmtpMode::Tls => {
            let tls = acceptor.accept(tcp).await?;
            let mut io = BufReader::new(tls);
            io.get_mut()
                .write_all(b"220 fake.devotion.test ESMTP\r\n")
                .await?;
            io.get_mut().flush().await?;
            smtp_session(&mut io, &state, true).await.map(|_| ())
        }
        SmtpMode::StartTls => {
            let mut io = BufReader::new(tcp);
            io.get_mut()
                .write_all(b"220 fake.devotion.test ESMTP\r\n")
                .await?;
            io.get_mut().flush().await?;
            if let SmtpNext::Upgrade = smtp_session(&mut io, &state, false).await? {
                let tls = acceptor.accept(io.into_inner()).await?;
                let mut io = BufReader::new(tls);
                smtp_session(&mut io, &state, true).await?;
            }
            Ok(())
        }
    }
}

async fn smtp_session<S>(
    io: &mut BufReader<S>,
    state: &Arc<Mutex<SmtpState>>,
    secure: bool,
) -> std::io::Result<SmtpNext>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let mut authed = false;
    let mut from = String::new();
    let mut to: Vec<String> = Vec::new();
    loop {
        let mut line = String::new();
        if io.read_line(&mut line).await? == 0 {
            return Ok(SmtpNext::Done);
        }
        let line = line.trim_end_matches(['\r', '\n']).to_string();
        let upper = line.to_ascii_uppercase();
        let logged = if upper.starts_with("AUTH ") {
            format!(
                "{} <redacted>",
                line.split_whitespace()
                    .take(2)
                    .collect::<Vec<_>>()
                    .join(" ")
            )
        } else {
            line.clone()
        };
        let quirks = {
            let mut s = state.lock().expect("fake smtp");
            s.commands.push(logged);
            s.quirks.clone()
        };
        let mode = state.lock().expect("fake smtp").mode;
        let reply: Vec<u8> = if upper.starts_with("EHLO") || upper.starts_with("HELO") {
            let mut r = String::from("250-fake.devotion.test\r\n250-8BITMIME\r\n");
            if secure {
                r.push_str("250 AUTH PLAIN LOGIN\r\n");
            } else if mode == SmtpMode::StartTls && !quirks.no_starttls {
                r.push_str("250 STARTTLS\r\n");
            } else {
                r.push_str("250 SIZE 35882577\r\n");
            }
            r.into_bytes()
        } else if upper == "STARTTLS"
            && !secure
            && mode == SmtpMode::StartTls
            && !quirks.no_starttls
        {
            let mut r = b"220 go ahead\r\n".to_vec();
            if quirks.inject_after_starttls {
                r.extend_from_slice(b"250 injected in clear\r\n");
            }
            io.get_mut().write_all(&r).await?;
            io.get_mut().flush().await?;
            return Ok(SmtpNext::Upgrade);
        } else if let Some(token) = upper.strip_prefix("AUTH PLAIN ").map(|_| &line[11..]) {
            let decoded = b64.decode(token.trim()).unwrap_or_default();
            let parts: Vec<&[u8]> = decoded.split(|b| *b == 0).collect();
            let s = state.lock().expect("fake smtp");
            authed = secure
                && parts.len() == 3
                && parts[1] == s.username.as_bytes()
                && parts[2] == s.password.as_bytes();
            if authed {
                b"235 ok\r\n".to_vec()
            } else {
                b"535 bad credentials\r\n".to_vec()
            }
        } else if upper == "AUTH LOGIN" {
            io.get_mut().write_all(b"334 VXNlcm5hbWU6\r\n").await?;
            io.get_mut().flush().await?;
            let mut user = String::new();
            io.read_line(&mut user).await?;
            io.get_mut().write_all(b"334 UGFzc3dvcmQ6\r\n").await?;
            io.get_mut().flush().await?;
            let mut pass = String::new();
            io.read_line(&mut pass).await?;
            state
                .lock()
                .expect("fake smtp")
                .commands
                .push("<redacted>".into());
            let s = state.lock().expect("fake smtp");
            authed = secure
                && b64.decode(user.trim()).unwrap_or_default() == s.username.as_bytes()
                && b64.decode(pass.trim()).unwrap_or_default() == s.password.as_bytes();
            if authed {
                b"235 ok\r\n".to_vec()
            } else {
                b"535 bad credentials\r\n".to_vec()
            }
        } else if let Some(rest) = upper.strip_prefix("MAIL FROM:") {
            if !authed {
                b"530 authentication required\r\n".to_vec()
            } else {
                from = line[10..]
                    .trim()
                    .trim_start_matches('<')
                    .trim_end_matches('>')
                    .to_string();
                let _ = rest;
                to.clear();
                b"250 ok\r\n".to_vec()
            }
        } else if upper.starts_with("RCPT TO:") {
            let rcpt = line[8..]
                .trim()
                .trim_start_matches('<')
                .trim_end_matches('>')
                .to_string();
            if quirks.refuse_recipient.as_deref() == Some(rcpt.as_str()) {
                b"550 no such user\r\n".to_vec()
            } else {
                to.push(rcpt);
                b"250 ok\r\n".to_vec()
            }
        } else if upper == "DATA" {
            io.get_mut().write_all(b"354 go\r\n").await?;
            io.get_mut().flush().await?;
            let mut data = Vec::new();
            loop {
                let mut l = Vec::new();
                if io.read_until(b'\n', &mut l).await? == 0 {
                    return Ok(SmtpNext::Done);
                }
                if l == b".\r\n" {
                    break;
                }
                let l = if l.starts_with(b"..") {
                    l[1..].to_vec()
                } else {
                    l
                };
                data.extend_from_slice(&l);
            }
            if quirks.drop_after_data {
                return Ok(SmtpNext::Done);
            }
            let message = SentMessage {
                from: from.clone(),
                to: to.clone(),
                data,
            };
            let hook = {
                let mut s = state.lock().expect("fake smtp");
                s.sent.push(message.clone());
                s.on_sent.clone()
            };
            if let Some(hook) = hook {
                hook(&message);
            }
            b"250 queued\r\n".to_vec()
        } else if upper == "QUIT" {
            io.get_mut().write_all(b"221 bye\r\n").await?;
            io.get_mut().flush().await?;
            return Ok(SmtpNext::Done);
        } else if upper == "RSET" || upper == "NOOP" {
            b"250 ok\r\n".to_vec()
        } else {
            b"500 unknown command\r\n".to_vec()
        };
        io.get_mut().write_all(&reply).await?;
        io.get_mut().flush().await?;
    }
}
