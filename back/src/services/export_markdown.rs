//! platform/export-data — page content (the editor's JSON document) to
//! CommonMark / GitHub-flavoured Markdown.
//!
//! Pure: no I/O. Links to uploads and to other exported pages are
//! resolved through `LinkResolver`, which the export service fills with
//! archive-relative paths.
//!
//! Rule of the module: **an unknown node never loses its text.** A node
//! type the converter does not know is rendered as its children (block
//! or inline), so a future editor plugin degrades to plain text instead
//! of vanishing from the export.

use serde_json::Value;
use uuid::Uuid;

/// Resolves the ids found in page content to links inside the archive.
/// Every returned path is already relative to the Markdown file being
/// written and percent-encoded.
pub trait LinkResolver {
    /// An uploaded file (`/api/files/{id}`) → relative path, when the
    /// file is part of the export.
    fn file(&self, id: Uuid) -> Option<String>;
    /// A page or database → `(title, relative path)`, when exported.
    fn block(&self, id: Uuid) -> Option<(String, String)>;
}

/// Inline element types: rendered inside a paragraph, never as blocks.
const INLINE_TYPES: &[&str] = &["a", "mention", "date", "inline_equation", "emoji"];

/// Extract the upload id from a URL pointing at `/api/files/{id}`
/// (relative or absolute).
pub fn file_id_from_url(url: &str) -> Option<Uuid> {
    let rest = &url[url.find("/api/files/")? + "/api/files/".len()..];
    let id = rest.split(['?', '#', '/']).next()?;
    Uuid::parse_str(id).ok()
}

/// Every upload referenced from a document, in first-seen order.
pub fn referenced_files(nodes: &Value, out: &mut Vec<Uuid>) {
    match nodes {
        Value::Array(items) => items.iter().for_each(|n| referenced_files(n, out)),
        Value::Object(map) => {
            if let Some(id) = map
                .get("url")
                .and_then(Value::as_str)
                .and_then(file_id_from_url)
                && !out.contains(&id)
            {
                out.push(id);
            }
            if let Some(children) = map.get("children") {
                referenced_files(children, out);
            }
        }
        _ => {}
    }
}

/// True when the document holds any visible text or non-text element
/// (an image, a divider…). The editor's empty document is a single
/// empty paragraph.
pub fn has_content(nodes: &Value) -> bool {
    fn visit(node: &Value) -> bool {
        match node {
            Value::Array(items) => items.iter().any(visit),
            Value::Object(map) => {
                if let Some(text) = map.get("text").and_then(Value::as_str) {
                    return !text.trim().is_empty();
                }
                let ty = map.get("type").and_then(Value::as_str).unwrap_or("p");
                if ty != "p" {
                    return true;
                }
                map.get("children").is_some_and(visit)
            }
            _ => false,
        }
    }
    visit(nodes)
}

/// Render a whole document. `nodes` is the page's `content` array;
/// anything else yields an empty string.
pub fn to_markdown(nodes: &Value, links: &dyn LinkResolver) -> String {
    let Some(items) = nodes.as_array() else {
        return String::new();
    };
    let mut out = render_blocks(items, links);
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

fn ty(node: &Value) -> &str {
    node.get("type").and_then(Value::as_str).unwrap_or("")
}

fn str_attr<'a>(node: &'a Value, key: &str) -> Option<&'a str> {
    node.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

fn children(node: &Value) -> &[Value] {
    node.get("children")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn is_block_element(node: &Value) -> bool {
    node.get("text").is_none() && !INLINE_TYPES.contains(&ty(node))
}

fn has_block_children(node: &Value) -> bool {
    children(node).iter().any(is_block_element)
}

/// Blocks separated by a blank line, except consecutive list items
/// which stay tight so they read as one list.
fn render_blocks(items: &[Value], links: &dyn LinkResolver) -> String {
    let mut out = String::new();
    let mut prev_was_list = false;
    // Running number per indent level for ordered lists.
    let mut counters: Vec<u64> = Vec::new();
    for node in items {
        let list_style = str_attr(node, "listStyleType");
        let rendered = match list_style {
            Some(style) => {
                let indent = node
                    .get("indent")
                    .and_then(Value::as_u64)
                    .unwrap_or(1)
                    .max(1) as usize;
                counters.truncate(indent);
                counters.resize(indent, 0);
                let start = node.get("listStart").and_then(Value::as_u64);
                let n = &mut counters[indent - 1];
                *n = start.unwrap_or(*n + 1);
                render_list_item(node, style, indent, *n, links)
            }
            None => {
                counters.clear();
                render_block(node, links)
            }
        };
        if rendered.is_empty() && list_style.is_none() {
            continue;
        }
        let is_list = list_style.is_some();
        if !out.is_empty() {
            out.push_str(if is_list && prev_was_list {
                "\n"
            } else {
                "\n\n"
            });
        }
        out.push_str(&rendered);
        prev_was_list = is_list;
    }
    out
}

fn render_list_item(
    node: &Value,
    style: &str,
    indent: usize,
    n: u64,
    links: &dyn LinkResolver,
) -> String {
    let pad = "  ".repeat(indent - 1);
    let marker = match style {
        "decimal" | "lower-alpha" | "upper-alpha" | "lower-roman" | "upper-roman" => {
            format!("{n}.")
        }
        "todo" => {
            let checked = node
                .get("checked")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            format!("- [{}]", if checked { "x" } else { " " })
        }
        _ => "-".to_string(),
    };
    // A heading or quote turned into a list item keeps its text only.
    let body = inline(children(node), links);
    let body = body.replace('\n', &format!("\n{pad}  "));
    format!("{pad}{marker} {body}").trim_end().to_string()
}

fn render_block(node: &Value, links: &dyn LinkResolver) -> String {
    if node.get("text").is_some() || INLINE_TYPES.contains(&ty(node)) {
        return inline(std::slice::from_ref(node), links);
    }
    match ty(node) {
        "p" | "" => inline(children(node), links),
        h @ ("h1" | "h2" | "h3" | "h4" | "h5" | "h6") => {
            let level: usize = h[1..].parse().unwrap_or(1);
            let text = inline(children(node), links).replace('\n', " ");
            if text.is_empty() {
                String::new()
            } else {
                format!("{} {text}", "#".repeat(level))
            }
        }
        "blockquote" => quote(&container(node, links)),
        "callout" => {
            let body = container(node, links);
            match str_attr(node, "icon") {
                Some(icon) => quote(&format!("{icon} {body}")),
                None => quote(&body),
            }
        }
        "hr" => "---".to_string(),
        "code_block" => {
            let lang = str_attr(node, "lang").unwrap_or("");
            let lines: Vec<String> = children(node).iter().map(plain_text).collect();
            let code = lines.join("\n");
            let fence = fence_for(&code);
            format!("{fence}{lang}\n{code}\n{fence}")
        }
        "table" => render_table(node, links),
        "img" | "image" => {
            let alt = caption(node).unwrap_or_default();
            match media_url(node, links) {
                Some(url) => format!("![{}]({url})", escape_inline(&alt)),
                None => escape_inline(&alt),
            }
        }
        "video" | "audio" | "file" | "media_embed" | "bookmark" => {
            let label = str_attr(node, "name")
                .map(str::to_string)
                .or_else(|| caption(node))
                .or_else(|| str_attr(node, "url").map(str::to_string))
                .unwrap_or_else(|| ty(node).to_string());
            match media_url(node, links) {
                Some(url) => format!("[{}]({url})", escape_inline(&label)),
                None => escape_inline(&label),
            }
        }
        "page_link" => block_link(node, "pageId", links),
        "database_view" => block_link(node, "collectionId", links),
        // databases/embed-linked-views — the resolver maps the linked
        // view to its source; nothing when the source is not exported.
        "linked_view" => block_link(node, "linkedViewId", links),
        "equation" => match str_attr(node, "texExpression") {
            Some(tex) => format!("$$\n{tex}\n$$"),
            None => String::new(),
        },
        // Layout containers and anything unknown: keep what is inside.
        _ => container(node, links),
    }
}

/// A container's children, as blocks when it holds blocks, else as one
/// paragraph of inline text.
fn container(node: &Value, links: &dyn LinkResolver) -> String {
    if has_block_children(node) {
        render_blocks(children(node), links)
    } else {
        inline(children(node), links)
    }
}

fn quote(body: &str) -> String {
    if body.is_empty() {
        return String::new();
    }
    body.lines()
        .map(|l| {
            if l.is_empty() {
                ">".to_string()
            } else {
                format!("> {l}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn fence_for(code: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in code.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    "`".repeat((longest + 1).max(3))
}

fn caption(node: &Value) -> Option<String> {
    node.get("caption")
        .and_then(Value::as_array)
        .map(|c| c.iter().map(plain_text).collect::<Vec<_>>().join(""))
        .filter(|s| !s.trim().is_empty())
}

fn media_url(node: &Value, links: &dyn LinkResolver) -> Option<String> {
    let url = str_attr(node, "url")?;
    Some(resolve_url(url, links))
}

/// Uploads point into the archive when exported; other URLs are kept
/// as written. An upload that is not in the archive keeps its server
/// URL so the reader still sees something was there.
fn resolve_url(url: &str, links: &dyn LinkResolver) -> String {
    match file_id_from_url(url).and_then(|id| links.file(id)) {
        Some(path) => path,
        None => url
            .replace(' ', "%20")
            .replace(')', "%29")
            .replace('(', "%28"),
    }
}

fn block_link(node: &Value, key: &str, links: &dyn LinkResolver) -> String {
    let target = str_attr(node, key).and_then(|s| Uuid::parse_str(s).ok());
    match target.and_then(|id| links.block(id)) {
        Some((title, path)) => format!("[{}]({path})", escape_inline(&title)),
        // Not exported (not the caller's, or deleted): say nothing about
        // it rather than leak a title or an id.
        None => String::new(),
    }
}

fn render_table(node: &Value, links: &dyn LinkResolver) -> String {
    let rows: Vec<Vec<String>> = children(node)
        .iter()
        .map(|row| {
            children(row)
                .iter()
                .map(|cell| {
                    let text = if has_block_children(cell) {
                        children(cell)
                            .iter()
                            .map(|b| render_block(b, links))
                            .collect::<Vec<_>>()
                            .join(" ")
                    } else {
                        inline(children(cell), links)
                    };
                    text.replace('\n', "<br>").replace('|', "\\|")
                })
                .collect()
        })
        .collect();
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    if width == 0 {
        return String::new();
    }
    let line = |cells: &[String]| {
        let mut padded: Vec<&str> = cells.iter().map(String::as_str).collect();
        padded.resize(width, "");
        format!("| {} |", padded.join(" | "))
    };
    let mut out = vec![
        line(&rows[0]),
        format!("|{}|", vec![" --- "; width].join("|")),
    ];
    out.extend(rows[1..].iter().map(|r| line(r)));
    out.join("\n")
}

/// The raw text of a subtree, marks and links dropped.
fn plain_text(node: &Value) -> String {
    if let Some(text) = node.get("text").and_then(Value::as_str) {
        return text.to_string();
    }
    children(node).iter().map(plain_text).collect()
}

fn inline(nodes: &[Value], links: &dyn LinkResolver) -> String {
    let mut out = String::new();
    for node in nodes {
        if let Some(text) = node.get("text").and_then(Value::as_str) {
            out.push_str(&marked(text, node));
            continue;
        }
        match ty(node) {
            "a" => {
                let label = inline(children(node), links);
                match str_attr(node, "url") {
                    Some(url) => {
                        let label = if label.is_empty() {
                            escape_inline(url)
                        } else {
                            label
                        };
                        out.push_str(&format!("[{label}]({})", resolve_url(url, links)));
                    }
                    None => out.push_str(&label),
                }
            }
            "mention" => {
                let value = str_attr(node, "value")
                    .map(str::to_string)
                    .unwrap_or_else(|| plain_text(node));
                out.push_str(&escape_inline(&format!("@{value}")));
            }
            "date" => match str_attr(node, "date") {
                Some(date) => out.push_str(date),
                None => out.push_str(&inline(children(node), links)),
            },
            "inline_equation" => match str_attr(node, "texExpression") {
                Some(tex) => out.push_str(&format!("${tex}$")),
                None => out.push_str(&inline(children(node), links)),
            },
            _ if is_block_element(node) => {
                // A block nested where text was expected (malformed or a
                // future plugin): keep its text on the same line.
                out.push_str(&render_block(node, links).replace("\n\n", " "));
            }
            _ => out.push_str(&inline(children(node), links)),
        }
    }
    out
}

/// Apply the text marks. Markers wrap the trimmed text: `** a**` is not
/// bold in CommonMark, so surrounding spaces stay outside.
fn marked(text: &str, node: &Value) -> String {
    let flag = |k: &str| node.get(k).and_then(Value::as_bool).unwrap_or(false);
    if text.trim().is_empty() {
        return text.to_string();
    }
    let lead = &text[..text.len() - text.trim_start().len()];
    let trail = &text[text.trim_end().len()..];
    let core = text.trim();
    let mut s = if flag("code") {
        let fence = if core.contains('`') { "``" } else { "`" };
        let pad = if core.starts_with('`') || core.ends_with('`') {
            " "
        } else {
            ""
        };
        format!("{fence}{pad}{core}{pad}{fence}")
    } else {
        escape_inline(core).replace('\n', "  \n")
    };
    if flag("strikethrough") {
        s = format!("~~{s}~~");
    }
    if flag("italic") {
        s = format!("*{s}*");
    }
    if flag("bold") {
        s = format!("**{s}**");
    }
    format!("{lead}{s}{trail}")
}

/// Escape the characters that would otherwise turn plain text into
/// markup. Deliberately short: over-escaping hurts readability in every
/// other tool.
pub(crate) fn escape_inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '*' | '_' | '`' | '[' | ']' | '<' | '>') {
            out.push('\\');
        }
        out.push(c);
    }
    // A leading `#` would read as a heading.
    if out.starts_with('#') {
        out.insert(0, '\\');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct NoLinks;
    impl LinkResolver for NoLinks {
        fn file(&self, _: Uuid) -> Option<String> {
            None
        }
        fn block(&self, _: Uuid) -> Option<(String, String)> {
            None
        }
    }

    struct Links(Uuid, Uuid);
    impl LinkResolver for Links {
        fn file(&self, id: Uuid) -> Option<String> {
            (id == self.0).then(|| "../files/photo.png".to_string())
        }
        fn block(&self, id: Uuid) -> Option<(String, String)> {
            (id == self.1).then(|| ("Budget".to_string(), "Budget.csv".to_string()))
        }
    }

    fn md(doc: Value) -> String {
        to_markdown(&doc, &NoLinks)
    }

    #[test]
    fn headings_paragraphs_marks_and_links() {
        let doc = json!([
            {"type": "h2", "children": [{"text": "Groceries"}]},
            {"type": "p", "children": [
                {"text": "Buy "}, {"text": "milk ", "bold": true}, {"text": "now", "italic": true},
                {"text": " — see "},
                {"type": "a", "url": "https://example.org", "children": [{"text": "shop"}]}
            ]}
        ]);
        assert_eq!(
            md(doc),
            "## Groceries\n\nBuy **milk** *now* — see [shop](https://example.org)\n"
        );
    }

    #[test]
    fn lists_stay_tight_and_number_per_level() {
        let doc = json!([
            {"type": "p", "listStyleType": "decimal", "indent": 1, "children": [{"text": "one"}]},
            {"type": "p", "listStyleType": "disc", "indent": 2, "children": [{"text": "nested"}]},
            {"type": "p", "listStyleType": "decimal", "indent": 1, "children": [{"text": "two"}]},
            {"type": "p", "listStyleType": "todo", "indent": 1, "checked": true, "children": [{"text": "done"}]},
            {"type": "p", "children": [{"text": "after"}]}
        ]);
        assert_eq!(md(doc), "1. one\n  - nested\n2. two\n- [x] done\n\nafter\n");
    }

    #[test]
    fn code_block_keeps_lines_and_language() {
        let doc = json!([{"type": "code_block", "lang": "rust", "children": [
            {"type": "code_line", "children": [{"text": "let a = 1;"}]},
            {"type": "code_line", "children": [{"text": "let *b* = a;"}]}
        ]}]);
        assert_eq!(md(doc), "```rust\nlet a = 1;\nlet *b* = a;\n```\n");
    }

    #[test]
    fn table_becomes_a_pipe_table() {
        let cell =
            |t: &str| json!({"type": "td", "children": [{"type": "p", "children": [{"text": t}]}]});
        let doc = json!([{"type": "table", "children": [
            {"type": "tr", "children": [cell("Item"), cell("Price")]},
            {"type": "tr", "children": [cell("Rent | flat"), cell("900")]}
        ]}]);
        assert_eq!(
            md(doc),
            "| Item | Price |\n| --- | --- |\n| Rent \\| flat | 900 |\n"
        );
    }

    #[test]
    fn unknown_nodes_keep_their_text() {
        let doc = json!([
            {"type": "future_widget", "children": [{"type": "p", "children": [{"text": "kept"}]}]},
            {"type": "p", "children": [{"type": "sparkle", "children": [{"text": "inline kept"}]}]}
        ]);
        assert_eq!(md(doc), "kept\n\ninline kept\n");
    }

    #[test]
    fn uploads_and_page_links_point_into_the_archive() {
        let file = Uuid::new_v4();
        let db = Uuid::new_v4();
        let doc = json!([
            {"type": "img", "url": format!("/api/files/{file}"), "children": [{"text": ""}]},
            {"type": "database_view", "collectionId": db.to_string(), "children": [{"text": ""}]},
            {"type": "page_link", "pageId": Uuid::new_v4().to_string(), "children": [{"text": ""}]}
        ]);
        assert_eq!(
            to_markdown(&doc, &Links(file, db)),
            "![](../files/photo.png)\n\n[Budget](Budget.csv)\n"
        );
    }

    #[test]
    fn plain_text_that_looks_like_markup_is_escaped() {
        let doc = json!([{"type": "p", "children": [{"text": "# not a *heading*"}]}]);
        assert_eq!(md(doc), "\\# not a \\*heading\\*\n");
    }

    #[test]
    fn referenced_files_are_found_at_any_depth() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let doc = json!([
            {"type": "column_group", "children": [{"type": "column", "children": [
                {"type": "img", "url": format!("http://host/api/files/{a}"), "children": []}
            ]}]},
            {"type": "p", "children": [{"type": "a", "url": format!("/api/files/{b}?x=1"), "children": []}]},
            {"type": "img", "url": "https://elsewhere/pic.png", "children": []}
        ]);
        let mut out = Vec::new();
        referenced_files(&doc, &mut out);
        assert_eq!(out, vec![a, b]);
    }

    #[test]
    fn empty_document_has_no_content() {
        assert!(!has_content(
            &json!([{"type": "p", "children": [{"text": ""}]}])
        ));
        assert!(has_content(
            &json!([{"type": "p", "children": [{"text": "x"}]}])
        ));
        assert!(has_content(
            &json!([{"type": "hr", "children": [{"text": ""}]}])
        ));
    }
}
