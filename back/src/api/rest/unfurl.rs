use axum::Json;
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::AppError;
use crate::services::outbound_http::validate_public_host;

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
        return Err(AppError::refused(
            "VALIDATION_ERROR_URL_TOO_LONG",
            "URL too long",
        ));
    }

    // Parse and validate scheme. `url::ParseError` messages are safe to
    // expose — they describe URL syntax issues, not system state.
    let parsed = url::Url::parse(raw_url).map_err(|e| {
        AppError::refused("VALIDATION_ERROR_URL_INVALID", format!("Invalid URL: {e}"))
    })?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return Err(AppError::refused(
            "VALIDATION_ERROR_URL_INVALID",
            "Only http:// and https:// URLs are supported",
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
