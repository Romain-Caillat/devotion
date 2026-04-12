use axum::response::IntoResponse;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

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

/// Fetch a URL and extract Open Graph / meta tags for bookmark previews.
pub async fn unfurl_url(
    axum::extract::Query(query): axum::extract::Query<UnfurlQuery>,
) -> Result<impl IntoResponse, AppError> {
    // Basic validation — only http/https
    let url = query.url.trim();
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err(AppError::ValidationError(
            "Only http:// and https:// URLs are supported".into(),
        ));
    }
    if url.len() > 2048 {
        return Err(AppError::ValidationError("URL too long".into()));
    }

    // Fetch with timeout and size limit
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .user_agent("Devotion/1.0 URL unfurler")
        .build()
        .map_err(|e| AppError::InternalError(format!("HTTP client error: {e}")))?;

    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| AppError::ValidationError(format!("Failed to fetch URL: {e}")))?;

    if !response.status().is_success() {
        return Err(AppError::ValidationError(format!(
            "URL returned {}",
            response.status()
        )));
    }

    // Limit to 5MB of HTML to avoid parsing huge documents
    let bytes = response
        .bytes()
        .await
        .map_err(|e| AppError::InternalError(format!("Failed to read body: {e}")))?;
    let limited = if bytes.len() > 5 * 1024 * 1024 {
        &bytes[..5 * 1024 * 1024]
    } else {
        &bytes[..]
    };
    let html = String::from_utf8_lossy(limited);

    let meta = extract_meta_tags(&html);
    let result = UnfurlResult {
        url: url.to_string(),
        title: meta.get("og:title").cloned().or_else(|| meta.get("title").cloned()),
        description: meta
            .get("og:description")
            .cloned()
            .or_else(|| meta.get("description").cloned()),
        image: meta.get("og:image").cloned(),
        favicon: meta.get("favicon").cloned(),
        site_name: meta.get("og:site_name").cloned(),
    };

    Ok(Json(json!({ "data": result })))
}

/// Lightweight meta tag extraction without a full HTML parser.
/// Looks for <title>, <meta name="..."> and <meta property="...">.
fn extract_meta_tags(html: &str) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();

    // <title>
    if let Some(start) = html.to_lowercase().find("<title>") {
        let rest = &html[start + 7..];
        if let Some(end) = rest.to_lowercase().find("</title>") {
            let title = rest[..end].trim().to_string();
            if !title.is_empty() {
                out.insert("title".to_string(), decode_html_entities(&title));
            }
        }
    }

    // Simple regex-like extraction for <meta ... > tags
    let lower = html.to_lowercase();
    let mut cursor = 0;
    while let Some(start) = lower[cursor..].find("<meta ") {
        let abs = cursor + start;
        if let Some(end) = html[abs..].find('>') {
            let tag = &html[abs..abs + end + 1];
            let tag_lower = &lower[abs..abs + end + 1];

            let name = extract_attr(tag_lower, tag, "name=\"")
                .or_else(|| extract_attr(tag_lower, tag, "name='"))
                .or_else(|| extract_attr(tag_lower, tag, "property=\""))
                .or_else(|| extract_attr(tag_lower, tag, "property='"));
            let content = extract_attr(tag_lower, tag, "content=\"")
                .or_else(|| extract_attr(tag_lower, tag, "content='"));

            if let (Some(n), Some(c)) = (name, content) {
                out.entry(n.to_lowercase())
                    .or_insert_with(|| decode_html_entities(&c));
            }
            cursor = abs + end + 1;
        } else {
            break;
        }
    }

    out
}

fn extract_attr(lower: &str, original: &str, prefix: &str) -> Option<String> {
    let start = lower.find(prefix)?;
    let value_start = start + prefix.len();
    let quote_char = prefix.chars().last()?;
    let rest = &original[value_start..];
    let end = rest.find(quote_char)?;
    Some(rest[..end].to_string())
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}
