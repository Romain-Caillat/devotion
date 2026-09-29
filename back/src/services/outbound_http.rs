//! Outbound HTTP on a user's behalf, with the SSRF guard shared by
//! every feature that makes the server fetch an address a user typed
//! (link previews, external calendar subscriptions).
//!
//! The rule: never contact a loopback, private, link-local, CGNAT,
//! unique-local or otherwise reserved address unless the operator opted
//! in. `validate_public_host` is the check; `fetch_public` is a full
//! fetch that also pins the checked addresses to the connection (no DNS
//! rebinding between check and connect), re-checks every redirect hop,
//! ignores proxy settings from the environment, and caps size and time.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::time::Duration;

use crate::error::AppError;

/// Resolve the host and check that every IP is publicly routable.
pub fn validate_public_host(host: &str, port: u16) -> Result<(), AppError> {
    // Handle the edge case where the "host" is literally an IP address string
    if let Ok(ip) = host.parse::<IpAddr>() {
        if !is_public_ip(&ip) {
            return Err(AppError::ValidationError(
                "Blocked: private, loopback, or reserved IP".into(),
            ));
        }
        return Ok(());
    }

    // Reject obviously unsafe hostnames even before DNS lookup
    if host.is_empty() || host == "localhost" || host.ends_with(".localhost") {
        return Err(AppError::ValidationError(
            "Blocked: localhost is not allowed".into(),
        ));
    }

    // DNS resolve and check every returned IP. OS-level DNS errors can
    // contain internal hostnames and errno numbers — hide them from the
    // client and log server-side instead.
    let addrs = (host, port)
        .to_socket_addrs()
        .map_err(|e| AppError::bad_request_hidden("DNS resolution failed", e))?;

    let mut saw_any = false;
    for addr in addrs {
        saw_any = true;
        if !is_public_ip(&addr.ip()) {
            return Err(AppError::ValidationError(
                "Blocked: host resolves to a private or reserved IP".into(),
            ));
        }
    }

    if !saw_any {
        return Err(AppError::ValidationError(
            "DNS returned no addresses".into(),
        ));
    }

    Ok(())
}

/// Returns true iff the IP is safe to contact over the public Internet.
pub fn is_public_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => is_public_ipv6(v6),
    }
}

fn is_public_ipv4(ip: &Ipv4Addr) -> bool {
    if ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast()
        || ip.is_link_local()
        || ip.is_private()
        || ip.is_documentation()
    {
        return false;
    }
    let octets = ip.octets();
    // CGNAT: 100.64.0.0/10
    if octets[0] == 100 && (octets[1] & 0xC0) == 64 {
        return false;
    }
    // Benchmark: 198.18.0.0/15
    if octets[0] == 198 && (octets[1] == 18 || octets[1] == 19) {
        return false;
    }
    // Reserved class E: 240.0.0.0/4
    if octets[0] >= 240 {
        return false;
    }
    // Cloud metadata (AWS/GCP/Azure/Alibaba use 169.254.169.254, already caught by link_local)
    true
}

fn is_public_ipv6(ip: &Ipv6Addr) -> bool {
    if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() {
        return false;
    }
    let segments = ip.segments();
    // Unique local addresses: fc00::/7
    if (segments[0] & 0xFE00) == 0xFC00 {
        return false;
    }
    // Link-local: fe80::/10
    if (segments[0] & 0xFFC0) == 0xFE80 {
        return false;
    }
    // Site-local (deprecated but still) / discard: 100::/64
    if segments[0] == 0x0100 && segments[1..4].iter().all(|&s| s == 0) {
        return false;
    }
    // IPv4-mapped: ::ffff:0:0/96 — validate the inner IPv4
    if segments[0..5].iter().all(|&s| s == 0) && segments[5] == 0xFFFF {
        let v4 = Ipv4Addr::new(
            (segments[6] >> 8) as u8,
            (segments[6] & 0xFF) as u8,
            (segments[7] >> 8) as u8,
            (segments[7] & 0xFF) as u8,
        );
        return is_public_ipv4(&v4);
    }
    true
}

/// Limits of one `fetch_public` call.
#[derive(Debug, Clone)]
pub struct FetchLimits {
    /// Contact private and loopback addresses too (operator opt-in).
    pub allow_private: bool,
    /// Largest body accepted, counted after decompression.
    pub max_bytes: usize,
    /// Whole fetch, redirects included.
    pub timeout: Duration,
    /// Redirect hops followed at most.
    pub max_redirects: usize,
    pub user_agent: &'static str,
}

/// Why a fetch failed. `Display` never contains the address: callers
/// store and show it, and the address may be a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    InvalidAddress(&'static str),
    Blocked,
    Unreachable,
    Timeout,
    Status(u16),
    TooManyRedirects,
    TooLarge(usize),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidAddress(why) => write!(f, "Invalid address: {why}"),
            Self::Blocked => {
                write!(
                    f,
                    "This address points to a private network, which is not allowed"
                )
            }
            Self::Unreachable => write!(f, "Could not reach the address"),
            Self::Timeout => write!(f, "The address took too long to answer"),
            Self::Status(code) => write!(f, "The address answered with HTTP {code}"),
            Self::TooManyRedirects => write!(f, "The address redirects too many times"),
            Self::TooLarge(max) => {
                write!(
                    f,
                    "The answer is larger than {} MB",
                    max.div_ceil(1024 * 1024)
                )
            }
        }
    }
}

/// GET `url` under the guard. Only `http` and `https`, no credentials in
/// the address, every hop checked and pinned. Transport error details
/// are logged without the address and never returned.
pub async fn fetch_public(url: &url::Url, limits: &FetchLimits) -> Result<Vec<u8>, FetchError> {
    match tokio::time::timeout(limits.timeout, fetch_hops(url.clone(), limits)).await {
        Ok(result) => result,
        Err(_) => Err(FetchError::Timeout),
    }
}

async fn fetch_hops(mut url: url::Url, limits: &FetchLimits) -> Result<Vec<u8>, FetchError> {
    for _ in 0..=limits.max_redirects {
        let response = send_one(&url, limits).await?;
        let status = response.status();
        if status.is_redirection() {
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or(FetchError::Status(status.as_u16()))?;
            url = url
                .join(location)
                .map_err(|_| FetchError::InvalidAddress("bad redirect"))?;
            continue;
        }
        if !status.is_success() {
            return Err(FetchError::Status(status.as_u16()));
        }
        return read_capped(response, limits.max_bytes).await;
    }
    Err(FetchError::TooManyRedirects)
}

/// One request, no redirect following: the caller re-enters here for
/// every hop, so each hop is checked like the first.
async fn send_one(url: &url::Url, limits: &FetchLimits) -> Result<reqwest::Response, FetchError> {
    if url.scheme() != "http" && url.scheme() != "https" {
        return Err(FetchError::InvalidAddress(
            "only http and https are supported",
        ));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(FetchError::InvalidAddress(
            "credentials in the address are not supported",
        ));
    }
    let port = url
        .port_or_known_default()
        .ok_or(FetchError::InvalidAddress("no port"))?;

    let mut builder = reqwest::Client::builder()
        // A proxy from the environment would connect on our behalf and
        // skip the address check.
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .user_agent(limits.user_agent);
    match url.host() {
        None => return Err(FetchError::InvalidAddress("no host")),
        Some(_) if limits.allow_private => {}
        Some(url::Host::Ipv4(ip)) => {
            if !is_public_ip(&IpAddr::V4(ip)) {
                return Err(FetchError::Blocked);
            }
        }
        Some(url::Host::Ipv6(ip)) => {
            if !is_public_ip(&IpAddr::V6(ip)) {
                return Err(FetchError::Blocked);
            }
        }
        Some(url::Host::Domain(domain)) => {
            let addrs = resolve_public(domain, port).await?;
            // Connect only to the addresses just checked.
            builder = builder.resolve_to_addrs(domain, &addrs);
        }
    }
    let client = builder.build().map_err(|e| {
        tracing::error!("outbound HTTP client build failed: {e}");
        FetchError::Unreachable
    })?;
    client.get(url.clone()).send().await.map_err(|e| {
        let timeout = e.is_timeout();
        tracing::warn!("outbound fetch failed: {}", e.without_url());
        if timeout {
            FetchError::Timeout
        } else {
            FetchError::Unreachable
        }
    })
}

async fn resolve_public(domain: &str, port: u16) -> Result<Vec<SocketAddr>, FetchError> {
    let domain = domain.trim_end_matches('.');
    if domain.eq_ignore_ascii_case("localhost")
        || domain.to_ascii_lowercase().ends_with(".localhost")
    {
        return Err(FetchError::Blocked);
    }
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((domain, port))
        .await
        .map_err(|e| {
            tracing::warn!("outbound fetch DNS lookup failed: {e}");
            FetchError::Unreachable
        })?
        .collect();
    if addrs.is_empty() {
        return Err(FetchError::Unreachable);
    }
    if addrs.iter().any(|a| !is_public_ip(&a.ip())) {
        return Err(FetchError::Blocked);
    }
    Ok(addrs)
}

async fn read_capped(mut response: reqwest::Response, max: usize) -> Result<Vec<u8>, FetchError> {
    if response.content_length().is_some_and(|n| n > max as u64) {
        return Err(FetchError::TooLarge(max));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| {
        let timeout = e.is_timeout();
        tracing::warn!("outbound fetch body read failed: {}", e.without_url());
        if timeout {
            FetchError::Timeout
        } else {
            FetchError::Unreachable
        }
    })? {
        if body.len() + chunk.len() > max {
            return Err(FetchError::TooLarge(max));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_loopback_ipv4() {
        assert!(!is_public_ipv4(&Ipv4Addr::new(127, 0, 0, 1)));
        assert!(!is_public_ipv4(&Ipv4Addr::new(0, 0, 0, 0)));
    }

    #[test]
    fn rejects_private_ipv4() {
        assert!(!is_public_ipv4(&Ipv4Addr::new(10, 0, 0, 1)));
        assert!(!is_public_ipv4(&Ipv4Addr::new(172, 16, 0, 1)));
        assert!(!is_public_ipv4(&Ipv4Addr::new(172, 31, 255, 255)));
        assert!(!is_public_ipv4(&Ipv4Addr::new(192, 168, 1, 1)));
    }

    #[test]
    fn rejects_link_local_and_metadata() {
        // 169.254.169.254 is AWS/GCP/Azure metadata — also link-local
        assert!(!is_public_ipv4(&Ipv4Addr::new(169, 254, 169, 254)));
        assert!(!is_public_ipv4(&Ipv4Addr::new(169, 254, 0, 1)));
    }

    #[test]
    fn rejects_cgnat() {
        // 100.64.0.0/10
        assert!(!is_public_ipv4(&Ipv4Addr::new(100, 64, 0, 1)));
        assert!(!is_public_ipv4(&Ipv4Addr::new(100, 127, 255, 255)));
    }

    #[test]
    fn accepts_public_ipv4() {
        assert!(is_public_ipv4(&Ipv4Addr::new(1, 1, 1, 1))); // Cloudflare
        assert!(is_public_ipv4(&Ipv4Addr::new(8, 8, 8, 8))); // Google DNS
        assert!(is_public_ipv4(&Ipv4Addr::new(93, 184, 216, 34))); // example.com at time of writing
    }

    #[test]
    fn rejects_loopback_ipv6() {
        assert!(!is_public_ipv6(&Ipv6Addr::LOCALHOST));
        assert!(!is_public_ipv6(&Ipv6Addr::UNSPECIFIED));
    }

    #[test]
    fn rejects_unique_local_ipv6() {
        let fc: Ipv6Addr = "fc00::1".parse().unwrap();
        let fd: Ipv6Addr = "fd00::1".parse().unwrap();
        assert!(!is_public_ipv6(&fc));
        assert!(!is_public_ipv6(&fd));
    }

    #[test]
    fn rejects_link_local_ipv6() {
        let ll: Ipv6Addr = "fe80::1".parse().unwrap();
        assert!(!is_public_ipv6(&ll));
    }

    #[test]
    fn accepts_public_ipv6() {
        let cf: Ipv6Addr = "2606:4700:4700::1111".parse().unwrap();
        assert!(is_public_ipv6(&cf));
    }

    #[test]
    fn rejects_ipv4_mapped_private() {
        // ::ffff:10.0.0.1 should be rejected
        let mapped: Ipv6Addr = "::ffff:10.0.0.1".parse().unwrap();
        assert!(!is_public_ipv6(&mapped));
    }

    #[test]
    fn validate_public_host_rejects_localhost() {
        assert!(validate_public_host("localhost", 80).is_err());
        assert!(validate_public_host("app.localhost", 80).is_err());
    }

    #[test]
    fn validate_public_host_rejects_explicit_private_ips() {
        assert!(validate_public_host("127.0.0.1", 80).is_err());
        assert!(validate_public_host("10.0.0.1", 80).is_err());
        assert!(validate_public_host("169.254.169.254", 80).is_err());
    }

    fn limits(allow_private: bool) -> FetchLimits {
        FetchLimits {
            allow_private,
            max_bytes: 1024,
            timeout: Duration::from_secs(5),
            max_redirects: 2,
            user_agent: "test",
        }
    }

    /// An HTTP server on 127.0.0.1 answering every request with
    /// `respond(path)`, one connection per request.
    async fn serve(respond: fn(&str) -> String) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let _ = sock.write_all(respond(&path).as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        format!("http://{addr}")
    }

    fn ok_body(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn redirect(to: &str) -> String {
        format!(
            "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
    }

    #[tokio::test]
    async fn fetch_refuses_loopback_unless_allowed() {
        let base = serve(|_| ok_body("hello")).await;
        let url = url::Url::parse(&base).unwrap();
        assert_eq!(
            fetch_public(&url, &limits(false)).await,
            Err(FetchError::Blocked)
        );
        assert_eq!(fetch_public(&url, &limits(true)).await.unwrap(), b"hello");
    }

    #[tokio::test]
    async fn fetch_refuses_localhost_names_credentials_and_other_schemes() {
        for addr in [
            "http://calendar.localhost/x.ics",
            "http://LOCALHOST./x.ics",
            "http://[::1]/x.ics",
            "http://169.254.169.254/latest",
        ] {
            let url = url::Url::parse(addr).unwrap();
            assert_eq!(
                fetch_public(&url, &limits(false)).await,
                Err(FetchError::Blocked),
                "{addr}"
            );
        }
        for addr in [
            "http://user:pw@example.com/x.ics",
            "file:///etc/passwd",
            "ftp://example.com/x.ics",
        ] {
            let url = url::Url::parse(addr).unwrap();
            assert!(
                matches!(
                    fetch_public(&url, &limits(true)).await,
                    Err(FetchError::InvalidAddress(_))
                ),
                "{addr}"
            );
        }
    }

    #[tokio::test]
    async fn fetch_follows_redirects_up_to_the_limit() {
        let base = serve(|path| match path {
            "/a" => redirect("/b"),
            "/b" => redirect("/c"),
            "/loop" => redirect("/loop"),
            _ => ok_body("done"),
        })
        .await;
        let url = url::Url::parse(&format!("{base}/a")).unwrap();
        assert_eq!(fetch_public(&url, &limits(true)).await.unwrap(), b"done");
        let url = url::Url::parse(&format!("{base}/loop")).unwrap();
        assert_eq!(
            fetch_public(&url, &limits(true)).await,
            Err(FetchError::TooManyRedirects)
        );
    }

    #[tokio::test]
    async fn fetch_caps_the_body_and_reports_the_status() {
        let base = serve(|path| match path {
            "/big" => ok_body(&"x".repeat(4096)),
            "/chunked" => format!(
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n1000\r\n{}\r\n0\r\n\r\n",
                "y".repeat(4096)
            ),
            _ => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
        })
        .await;
        let big = url::Url::parse(&format!("{base}/big")).unwrap();
        assert_eq!(
            fetch_public(&big, &limits(true)).await,
            Err(FetchError::TooLarge(1024))
        );
        let chunked = url::Url::parse(&format!("{base}/chunked")).unwrap();
        assert_eq!(
            fetch_public(&chunked, &limits(true)).await,
            Err(FetchError::TooLarge(1024))
        );
        let missing = url::Url::parse(&format!("{base}/missing")).unwrap();
        assert_eq!(
            fetch_public(&missing, &limits(true)).await,
            Err(FetchError::Status(404))
        );
    }
}
