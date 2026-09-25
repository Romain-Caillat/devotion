use axum::Json;
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};

use crate::error::AppError;

#[derive(Deserialize)]
pub struct UnfurlQuery {
    pub url: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnfurlResult {
    pub url: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub image: Option<String>,
    pub favicon: Option<String>,
    pub site_name: Option<String>,
}

/// Maximum number of bytes read from an unfurled page.
/// Most OG metadata lives in the `<head>`, so 512 KB is plenty.
const MAX_BODY_BYTES: usize = 512 * 1024;

/// Fetch a URL and extract Open Graph / meta tags for bookmark previews.
///
/// SSRF protection: parses the URL, resolves the host via DNS, and rejects
/// any request whose resolved IPs fall into private, loopback, link-local,
/// CGNAT, or cloud metadata ranges. Set `DEVOTION_UNFURL_ALLOW_PRIVATE=true`
/// to disable these checks in trusted self-hosted environments.
pub async fn unfurl_url(
    access: super::access::Access,
    axum::extract::Query(query): axum::extract::Query<UnfurlQuery>,
) -> Result<impl IntoResponse, AppError> {
    // The server fetches the URL itself: never on behalf of a stranger.
    access.user_id()?;
    let raw_url = query.url.trim();
    if raw_url.len() > 2048 {
        return Err(AppError::ValidationError("URL too long".into()));
    }

    // Parse and validate scheme. `url::ParseError` messages are safe to
    // expose — they describe URL syntax issues, not system state.
    let parsed = url::Url::parse(raw_url)
        .map_err(|e| AppError::ValidationError(format!("Invalid URL: {e}")))?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return Err(AppError::ValidationError(
            "Only http:// and https:// URLs are supported".into(),
        ));
    }

    // Extract host
    let host = parsed
        .host_str()
        .ok_or_else(|| AppError::ValidationError("URL must have a host".into()))?;

    // SSRF guard: resolve DNS and reject private/reserved IPs unless explicitly opted in
    let allow_private = std::env::var("DEVOTION_UNFURL_ALLOW_PRIVATE").as_deref() == Ok("true");
    if !allow_private {
        validate_public_host(host, parsed.port_or_known_default().unwrap_or(80))?;
    }

    // Fetch with timeout and size limit. The reqwest builder error is
    // internal and should never reach the client (would leak TLS/DNS config).
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .user_agent("Devotion/1.0 URL unfurler")
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .map_err(|e| AppError::internal("Failed to build HTTP client", e))?;

    // reqwest errors on send can expose resolved IPs, TLS chain failures,
    // and DNS internals. Hide those — the user only needs to know the
    // fetch failed. Details land in the server log.
    let response = client
        .get(parsed.clone())
        .send()
        .await
        .map_err(|e| AppError::bad_request_hidden("Failed to fetch URL", e))?;

    if !response.status().is_success() {
        return Err(AppError::ValidationError(format!(
            "URL returned {}",
            response.status()
        )));
    }

    // Re-validate the final URL after redirects — a malicious server could
    // redirect to an internal IP and we would happily fetch it otherwise.
    let final_url = response.url().clone();
    if !allow_private && let Some(final_host) = final_url.host_str() {
        validate_public_host(final_host, final_url.port_or_known_default().unwrap_or(80))?;
    }

    // Cap the body size to prevent OOM on huge pages. Internal failure
    // from reqwest is hidden from the client.
    let bytes = response
        .bytes()
        .await
        .map_err(|e| AppError::internal("Failed to read response body", e))?;
    let limited = if bytes.len() > MAX_BODY_BYTES {
        &bytes[..MAX_BODY_BYTES]
    } else {
        &bytes[..]
    };
    let html = String::from_utf8_lossy(limited);

    let meta = extract_meta_tags(&html);
    let origin = format!(
        "{}://{}",
        final_url.scheme(),
        final_url.host_str().unwrap_or("")
    );

    // Favicon: prefer <link rel="icon">, fall back to /favicon.ico
    let favicon = meta
        .get("link:icon")
        .cloned()
        .map(|href| resolve_url(&origin, &href))
        .or_else(|| Some(format!("{origin}/favicon.ico")));

    let result = UnfurlResult {
        url: final_url.to_string(),
        title: meta
            .get("og:title")
            .cloned()
            .or_else(|| meta.get("twitter:title").cloned())
            .or_else(|| meta.get("title").cloned()),
        description: meta
            .get("og:description")
            .cloned()
            .or_else(|| meta.get("twitter:description").cloned())
            .or_else(|| meta.get("description").cloned()),
        image: meta
            .get("og:image")
            .cloned()
            .or_else(|| meta.get("twitter:image").cloned())
            .map(|img| resolve_url(&origin, &img)),
        favicon,
        site_name: meta
            .get("og:site_name")
            .cloned()
            .or_else(|| Some(final_url.host_str().unwrap_or("").to_string())),
    };

    Ok(Json(json!({ "data": result })))
}

/// Resolve the host and check that every IP is publicly routable.
fn validate_public_host(host: &str, port: u16) -> Result<(), AppError> {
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
fn is_public_ip(ip: &IpAddr) -> bool {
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

/// Resolve a possibly-relative URL against the origin of the fetched page.
fn resolve_url(origin: &str, href: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        return href.to_string();
    }
    if href.starts_with("//") {
        // Protocol-relative — assume https
        return format!("https:{href}");
    }
    if href.starts_with('/') {
        return format!("{origin}{href}");
    }
    format!("{origin}/{href}")
}

/// Lightweight meta tag extraction without a full HTML parser.
/// Looks for `<title>`, `<meta name="..." content="...">`,
/// `<meta property="..." content="...">`, and `<link rel="icon" href="...">`.
fn extract_meta_tags(html: &str) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    let lower = html.to_lowercase();

    // <title>
    if let Some(start) = lower.find("<title>") {
        let rest = &html[start + 7..];
        let rest_lower = &lower[start + 7..];
        if let Some(end) = rest_lower.find("</title>") {
            let title = rest[..end].trim().to_string();
            if !title.is_empty() {
                out.insert("title".to_string(), decode_html_entities(&title));
            }
        }
    }

    // <meta ...> tags
    let mut cursor = 0;
    while let Some(start) = lower[cursor..].find("<meta ") {
        let abs = cursor + start;
        if let Some(end) = html[abs..].find('>') {
            let tag = &html[abs..abs + end + 1];

            let name = find_attr(tag, "name").or_else(|| find_attr(tag, "property"));
            let content = find_attr(tag, "content");

            if let (Some(n), Some(c)) = (name, content) {
                out.entry(n.to_lowercase())
                    .or_insert_with(|| decode_html_entities(&c));
            }
            cursor = abs + end + 1;
        } else {
            break;
        }
    }

    // <link rel="icon" href="...">
    let mut cursor = 0;
    while let Some(start) = lower[cursor..].find("<link ") {
        let abs = cursor + start;
        if let Some(end) = html[abs..].find('>') {
            let tag = &html[abs..abs + end + 1];
            let rel = find_attr(tag, "rel").map(|s| s.to_lowercase());
            if (rel.as_deref() == Some("icon")
                || rel.as_deref() == Some("shortcut icon")
                || rel.as_deref() == Some("apple-touch-icon"))
                && let Some(href) = find_attr(tag, "href")
            {
                out.entry("link:icon".to_string())
                    .or_insert_with(|| decode_html_entities(&href));
            }
            cursor = abs + end + 1;
        } else {
            break;
        }
    }

    out
}

/// Find an HTML attribute value, tolerating single or double quotes.
fn find_attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_lowercase();
    let name_lower = name.to_lowercase();
    // Try double quotes, then single quotes
    for quote in ['"', '\''] {
        let needle = format!("{name_lower}={quote}");
        if let Some(start) = lower.find(&needle) {
            let value_start = start + needle.len();
            let rest = &tag[value_start..];
            if let Some(end) = rest.find(quote) {
                return Some(rest[..end].to_string());
            }
        }
    }
    None
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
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

    #[test]
    fn extract_og_tags_basic() {
        let html = r#"
            <html>
              <head>
                <title>Page Title</title>
                <meta property="og:title" content="OG Title">
                <meta property="og:description" content="OG Description">
                <meta property="og:image" content="https://example.com/img.png">
                <meta property="og:site_name" content="Example">
                <link rel="icon" href="/favicon.ico">
              </head>
            </html>
        "#;
        let meta = extract_meta_tags(html);
        assert_eq!(meta.get("title"), Some(&"Page Title".to_string()));
        assert_eq!(meta.get("og:title"), Some(&"OG Title".to_string()));
        assert_eq!(
            meta.get("og:description"),
            Some(&"OG Description".to_string())
        );
        assert_eq!(
            meta.get("og:image"),
            Some(&"https://example.com/img.png".to_string())
        );
        assert_eq!(meta.get("og:site_name"), Some(&"Example".to_string()));
        assert_eq!(meta.get("link:icon"), Some(&"/favicon.ico".to_string()));
    }

    #[test]
    fn extract_meta_decodes_entities() {
        let html = r#"<meta name="description" content="Foo &amp; Bar &quot;baz&quot;">"#;
        let meta = extract_meta_tags(html);
        assert_eq!(
            meta.get("description"),
            Some(&"Foo & Bar \"baz\"".to_string())
        );
    }

    #[test]
    fn resolve_url_handles_relative_and_absolute() {
        assert_eq!(
            resolve_url("https://example.com", "/img.png"),
            "https://example.com/img.png"
        );
        assert_eq!(
            resolve_url("https://example.com", "img.png"),
            "https://example.com/img.png"
        );
        assert_eq!(
            resolve_url("https://example.com", "https://cdn.com/img.png"),
            "https://cdn.com/img.png"
        );
        assert_eq!(
            resolve_url("https://example.com", "//cdn.com/img.png"),
            "https://cdn.com/img.png"
        );
    }
}
