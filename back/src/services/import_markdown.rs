//! platform/import-existing-data — Markdown (CommonMark + GFM, as
//! written by Notion, Obsidian and most note tools) to the editor's JSON
//! document.
//!
//! The inverse of `export_markdown`, and it emits exactly the node
//! shapes that module reads: lists are paragraphs carrying
//! `listStyleType` / `indent` / `checked`, code blocks hold `code_line`
//! children, tables hold `tr` > `th`/`td` > `p`.
//!
//! Pure: no I/O. Links are resolved through `Links`, which the import
//! service fills after it has created the pages and uploaded the files.
//!
//! Rule of the module, mirrored from the export: **text is never
//! dropped.** Markup the editor has no node for (raw HTML, footnotes)
//! degrades to its text.

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// What a link in the Markdown points at, once the import knows.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Page(Uuid),
    Database(Uuid),
    /// An uploaded file; `image` renders it inline.
    File {
        id: Uuid,
        name: String,
        image: bool,
    },
    /// Kept as written (web links, mail links, anchors).
    External(String),
}

/// Resolves a link destination exactly as written in the Markdown.
/// `None` means "nothing to link to": the link text is kept, the link
/// is dropped.
pub trait Links {
    fn resolve(&self, href: &str) -> Option<Target>;
}

fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH
}

/// Every link and image destination in the document, in first-seen
/// order. The service resolves these before converting.
pub fn hrefs(md: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for event in Parser::new_ext(md, options()) {
        if let Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) = event {
            let s = dest_url.to_string();
            if !s.is_empty() && !out.contains(&s) {
                out.push(s);
            }
        }
    }
    out
}

/// Split a leading `# Title` line off the document. Notion writes the
/// page title that way; most note tools do too.
pub fn split_title(md: &str) -> (Option<String>, &str) {
    let md = md.strip_prefix('\u{feff}').unwrap_or(md);
    let trimmed = md.trim_start_matches(['\n', '\r', ' ', '\t']);
    let Some(rest) = trimmed.strip_prefix("# ") else {
        return (None, md);
    };
    let (line, body) = rest.split_once('\n').unwrap_or((rest, ""));
    let title = line.trim().trim_end_matches('#').trim();
    if title.is_empty() {
        return (None, md);
    }
    (Some(title.to_string()), body)
}

/// Split off the `Key: value` lines Notion writes under the title of a
/// database entry. Only keys `is_key` accepts are taken, so a body that
/// happens to start with "Note: …" stays intact when "Note" is no
/// column. Returns the pairs and the remaining body.
pub fn split_property_lines(
    body: &str,
    is_key: impl Fn(&str) -> bool,
) -> (Vec<(String, String)>, &str) {
    let mut props = Vec::new();
    let mut rest = body.trim_start_matches(['\n', '\r']);
    loop {
        let (line, after) = rest.split_once('\n').unwrap_or((rest, ""));
        let Some((key, value)) = line.split_once(": ") else {
            break;
        };
        let key = key.trim();
        if key.is_empty() || !is_key(key) {
            break;
        }
        props.push((key.to_string(), value.trim().to_string()));
        rest = after;
        if rest.is_empty() {
            break;
        }
    }
    (props, rest)
}

/// Convert a document. Never empty: a blank document is the editor's
/// empty paragraph.
pub fn to_nodes(md: &str, links: &dyn Links) -> Vec<Value> {
    let tree = parse(md);
    let mut out = Vec::new();
    emit_blocks(&tree.children, links, 0, &mut out);
    if out.is_empty() {
        out.push(paragraph(vec![]));
    }
    out
}

// ---------------------------------------------------------------------
// Parse: pulldown's event stream → a small owned tree.
// ---------------------------------------------------------------------

#[derive(Debug, Clone)]
enum K {
    Root,
    Para,
    Heading(u8),
    Quote,
    Code {
        lang: String,
        body: String,
    },
    Html(String),
    List(Option<u64>),
    Item(Option<bool>),
    Table,
    Row {
        head: bool,
    },
    Cell,
    Em,
    Strong,
    Strike,
    Link(String),
    Image(String),
    Text(String),
    CodeSpan(String),
    InlineMath(String),
    DisplayMath(String),
    Rule,
    /// Something unsupported whose children are kept (footnotes,
    /// definition lists, super/subscript).
    Transparent,
}

#[derive(Debug, Clone)]
struct N {
    kind: K,
    children: Vec<N>,
}

impl N {
    fn new(kind: K) -> Self {
        Self {
            kind,
            children: Vec::new(),
        }
    }
}

fn parse(md: &str) -> N {
    let mut stack = vec![N::new(K::Root)];
    let push_leaf = |stack: &mut Vec<N>, n: N| stack.last_mut().expect("root").children.push(n);
    for event in Parser::new_ext(md, options()) {
        match event {
            Event::Start(tag) => {
                let kind = match tag {
                    Tag::Paragraph => K::Para,
                    Tag::Heading { level, .. } => K::Heading(level as u8),
                    Tag::BlockQuote(_) => K::Quote,
                    Tag::CodeBlock(kind) => K::Code {
                        lang: match kind {
                            CodeBlockKind::Fenced(l) => {
                                l.split_whitespace().next().unwrap_or("").to_string()
                            }
                            CodeBlockKind::Indented => String::new(),
                        },
                        body: String::new(),
                    },
                    Tag::HtmlBlock => K::Html(String::new()),
                    Tag::List(start) => K::List(start),
                    Tag::Item => K::Item(None),
                    Tag::Table(_) => K::Table,
                    Tag::TableHead => K::Row { head: true },
                    Tag::TableRow => K::Row { head: false },
                    Tag::TableCell => K::Cell,
                    Tag::Emphasis => K::Em,
                    Tag::Strong => K::Strong,
                    Tag::Strikethrough => K::Strike,
                    Tag::Link { dest_url, .. } => K::Link(dest_url.to_string()),
                    Tag::Image { dest_url, .. } => K::Image(dest_url.to_string()),
                    _ => K::Transparent,
                };
                stack.push(N::new(kind));
            }
            Event::End(_) => {
                if stack.len() > 1 {
                    let node = stack.pop().expect("checked");
                    push_leaf(&mut stack, node);
                }
            }
            Event::Text(t) => {
                let top = stack.last_mut().expect("root");
                match &mut top.kind {
                    K::Code { body, .. } => body.push_str(&t),
                    K::Html(body) => body.push_str(&t),
                    _ => top.children.push(N::new(K::Text(t.to_string()))),
                }
            }
            Event::Code(t) => push_leaf(&mut stack, N::new(K::CodeSpan(t.to_string()))),
            Event::InlineMath(t) => push_leaf(&mut stack, N::new(K::InlineMath(t.to_string()))),
            Event::DisplayMath(t) => push_leaf(&mut stack, N::new(K::DisplayMath(t.to_string()))),
            Event::Html(t) => {
                let top = stack.last_mut().expect("root");
                match &mut top.kind {
                    K::Html(body) => body.push_str(&t),
                    _ => top.children.push(N::new(K::Html(t.to_string()))),
                }
            }
            Event::InlineHtml(t) => {
                let text = if is_br(&t) {
                    "\n".to_string()
                } else {
                    String::new()
                };
                if !text.is_empty() {
                    push_leaf(&mut stack, N::new(K::Text(text)));
                }
            }
            Event::FootnoteReference(t) => {
                push_leaf(&mut stack, N::new(K::Text(format!("[^{t}]"))))
            }
            // Line structure of notes is meaningful: keep it.
            Event::SoftBreak | Event::HardBreak => {
                push_leaf(&mut stack, N::new(K::Text("\n".into())))
            }
            Event::Rule => push_leaf(&mut stack, N::new(K::Rule)),
            Event::TaskListMarker(checked) => {
                if let Some(item) = stack
                    .iter_mut()
                    .rev()
                    .find(|n| matches!(n.kind, K::Item(_)))
                {
                    item.kind = K::Item(Some(checked));
                }
            }
        }
    }
    while stack.len() > 1 {
        let node = stack.pop().expect("checked");
        stack.last_mut().expect("root").children.push(node);
    }
    stack.pop().expect("root")
}

fn is_br(html: &str) -> bool {
    let t = html.trim().to_ascii_lowercase();
    t == "<br>" || t == "<br/>" || t == "<br />"
}

/// Text of an HTML fragment, tags removed and the common entities decoded.
fn strip_html(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    let mut tag = String::new();
    for c in html.chars() {
        match c {
            '<' => {
                in_tag = true;
                tag.clear();
            }
            '>' if in_tag => {
                in_tag = false;
                if is_br(&format!("<{tag}>")) {
                    out.push('\n');
                }
            }
            _ if in_tag => tag.push(c),
            _ => out.push(c),
        }
    }
    out.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

// ---------------------------------------------------------------------
// Emit: owned tree → editor JSON.
// ---------------------------------------------------------------------

fn empty_text() -> Value {
    json!({ "text": "" })
}

fn with_children(mut node: Map<String, Value>, children: Vec<Value>) -> Value {
    let children = if children.is_empty() {
        vec![empty_text()]
    } else {
        children
    };
    node.insert("children".into(), Value::Array(children));
    Value::Object(node)
}

fn element(ty: &str, children: Vec<Value>) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!(ty));
    with_children(m, children)
}

fn paragraph(children: Vec<Value>) -> Value {
    element("p", children)
}

fn void(ty: &str, attrs: Value) -> Value {
    let mut m = attrs.as_object().cloned().unwrap_or_default();
    m.insert("type".into(), json!(ty));
    with_children(m, vec![])
}

fn is_inline(k: &K) -> bool {
    matches!(
        k,
        K::Text(_)
            | K::Em
            | K::Strong
            | K::Strike
            | K::Link(_)
            | K::Image(_)
            | K::CodeSpan(_)
            | K::InlineMath(_)
            | K::Transparent
    )
}

fn plain(nodes: &[N]) -> String {
    let mut s = String::new();
    for n in nodes {
        match &n.kind {
            K::Text(t) | K::CodeSpan(t) | K::InlineMath(t) => s.push_str(t),
            K::Html(h) => s.push_str(&strip_html(h)),
            K::Code { body, .. } => s.push_str(body),
            _ => s.push_str(&plain(&n.children)),
        }
    }
    s
}

#[derive(Default, Clone, Copy)]
struct Marks {
    bold: bool,
    italic: bool,
    strike: bool,
}

fn leaf(text: &str, m: Marks, code: bool) -> Value {
    let mut o = Map::new();
    o.insert("text".into(), json!(text));
    if m.bold {
        o.insert("bold".into(), json!(true));
    }
    if m.italic {
        o.insert("italic".into(), json!(true));
    }
    if m.strike {
        o.insert("strikethrough".into(), json!(true));
    }
    if code {
        o.insert("code".into(), json!(true));
    }
    Value::Object(o)
}

/// Inline content. Images cannot sit inside a paragraph in the editor:
/// they are pushed to `hoisted` and emitted right after the block.
fn emit_inlines(
    nodes: &[N],
    m: Marks,
    links: &dyn Links,
    out: &mut Vec<Value>,
    hoisted: &mut Vec<Value>,
) {
    for n in nodes {
        match &n.kind {
            K::Text(t) => out.push(leaf(t, m, false)),
            K::CodeSpan(t) => out.push(leaf(t, m, true)),
            K::InlineMath(t) => out.push(json!({
                "type": "inline_equation",
                "texExpression": t,
                "children": [empty_text()],
            })),
            K::Em => emit_inlines(
                &n.children,
                Marks { italic: true, ..m },
                links,
                out,
                hoisted,
            ),
            K::Strong => emit_inlines(&n.children, Marks { bold: true, ..m }, links, out, hoisted),
            K::Strike => emit_inlines(
                &n.children,
                Marks { strike: true, ..m },
                links,
                out,
                hoisted,
            ),
            K::Link(href) => {
                let mut label = Vec::new();
                emit_inlines(&n.children, m, links, &mut label, hoisted);
                let url = match links.resolve(href) {
                    Some(Target::Page(id)) => Some(format!("/page/{id}")),
                    Some(Target::Database(id)) => Some(format!("/database/{id}")),
                    Some(Target::File { id, .. }) => Some(format!("/api/files/{id}")),
                    Some(Target::External(u)) => Some(u),
                    None => None,
                };
                match url {
                    Some(url) => {
                        if label.is_empty() {
                            label.push(leaf(&url, m, false));
                        }
                        out.push(json!({ "type": "a", "url": url, "children": label }));
                    }
                    None => out.extend(label),
                }
            }
            K::Image(href) => match image_block(href, &plain(&n.children), links) {
                Some(block) => hoisted.push(block),
                None => {
                    let alt = plain(&n.children);
                    if !alt.is_empty() {
                        out.push(leaf(&alt, m, false));
                    }
                }
            },
            K::Html(h) => {
                let t = strip_html(h);
                if !t.is_empty() {
                    out.push(leaf(&t, m, false));
                }
            }
            _ => emit_inlines(&n.children, m, links, out, hoisted),
        }
    }
}

fn caption(alt: &str) -> Value {
    if alt.trim().is_empty() {
        json!(null)
    } else {
        json!([{ "text": alt }])
    }
}

fn image_block(href: &str, alt: &str, links: &dyn Links) -> Option<Value> {
    let url = match links.resolve(href)? {
        Target::File { id, .. } => format!("/api/files/{id}"),
        Target::External(u) => u,
        // An image pointing at a page: nothing to show.
        Target::Page(_) | Target::Database(_) => return None,
    };
    let mut attrs = json!({ "url": url });
    if !alt.trim().is_empty() {
        attrs["caption"] = caption(alt);
    }
    Some(void("img", attrs))
}

/// A paragraph made of one link (or image) and nothing else is how
/// Notion writes a sub-page, an embedded database or an attachment: it
/// becomes the matching block rather than a line of link text.
fn lone_link_block(children: &[N], links: &dyn Links) -> Option<Value> {
    let significant: Vec<&N> = children
        .iter()
        .filter(|n| !matches!(&n.kind, K::Text(t) if t.trim().is_empty()))
        .collect();
    let [only] = significant.as_slice() else {
        return None;
    };
    match &only.kind {
        K::Image(href) => image_block(href, &plain(&only.children), links),
        K::Link(href) => match links.resolve(href)? {
            Target::Page(id) => Some(void("page_link", json!({ "pageId": id }))),
            Target::Database(id) => Some(void("database_view", json!({ "collectionId": id }))),
            Target::File { id, name, image } => {
                let url = format!("/api/files/{id}");
                if image {
                    Some(void("img", json!({ "url": url })))
                } else {
                    Some(void("file", json!({ "url": url, "name": name })))
                }
            }
            Target::External(_) => None,
        },
        _ => None,
    }
}

fn inline_block(ty: &str, children: &[N], links: &dyn Links, out: &mut Vec<Value>) {
    let mut inl = Vec::new();
    let mut hoisted = Vec::new();
    emit_inlines(children, Marks::default(), links, &mut inl, &mut hoisted);
    let only_images = inl.is_empty() && !hoisted.is_empty();
    if !only_images {
        out.push(element(ty, inl));
    }
    out.extend(hoisted);
}

fn emit_blocks(nodes: &[N], links: &dyn Links, depth: u64, out: &mut Vec<Value>) {
    // Inline runs directly under a container (tight list items, bare
    // text) are gathered into one paragraph.
    let mut run: Vec<N> = Vec::new();
    let flush = |run: &mut Vec<N>, out: &mut Vec<Value>| {
        if run.is_empty() {
            return;
        }
        let nodes = std::mem::take(run);
        if !plain(&nodes).trim().is_empty() || nodes.iter().any(|n| matches!(n.kind, K::Image(_))) {
            inline_block("p", &nodes, links, out);
        }
    };
    for n in nodes {
        if is_inline(&n.kind) {
            run.push(n.clone());
            continue;
        }
        flush(&mut run, out);
        match &n.kind {
            K::Para => match lone_link_block(&n.children, links) {
                Some(block) => out.push(block),
                None => inline_block("p", &n.children, links, out),
            },
            K::Heading(level) => inline_block(
                &format!("h{}", level.clamp(&1, &6)),
                &n.children,
                links,
                out,
            ),
            K::Quote => {
                // The editor's quote holds one run of text: paragraphs
                // are joined by line breaks.
                let mut inl = Vec::new();
                let mut hoisted = Vec::new();
                for (i, child) in n.children.iter().enumerate() {
                    if i > 0 {
                        inl.push(leaf("\n", Marks::default(), false));
                    }
                    let kids = if is_inline(&child.kind) {
                        std::slice::from_ref(child)
                    } else {
                        child.children.as_slice()
                    };
                    emit_inlines(kids, Marks::default(), links, &mut inl, &mut hoisted);
                }
                out.push(element("blockquote", inl));
                out.extend(hoisted);
            }
            K::Code { lang, body } => {
                let body = body.strip_suffix('\n').unwrap_or(body);
                let lines: Vec<Value> = body
                    .split('\n')
                    .map(|l| element("code_line", vec![json!({ "text": l })]))
                    .collect();
                let mut m = Map::new();
                m.insert("type".into(), json!("code_block"));
                if !lang.is_empty() {
                    m.insert("lang".into(), json!(lang));
                }
                out.push(with_children(m, lines));
            }
            K::Html(h) => {
                for line in strip_html(h).split('\n') {
                    if !line.trim().is_empty() {
                        out.push(paragraph(vec![json!({ "text": line.trim() })]));
                    }
                }
            }
            K::List(start) => {
                let ordered = start.is_some();
                for (i, item) in n.children.iter().enumerate() {
                    let K::Item(task) = item.kind else { continue };
                    let style = match (task, ordered) {
                        (Some(_), _) => "todo",
                        (None, true) => "decimal",
                        (None, false) => "disc",
                    };
                    emit_item(
                        item,
                        style,
                        task,
                        if i == 0 { *start } else { None },
                        depth + 1,
                        links,
                        out,
                    );
                }
            }
            K::Table => {
                let rows: Vec<Value> = n
                    .children
                    .iter()
                    .filter_map(|row| {
                        let K::Row { head } = row.kind else {
                            return None;
                        };
                        let cells = row
                            .children
                            .iter()
                            .map(|cell| {
                                let mut inl = Vec::new();
                                let mut hoisted = Vec::new();
                                emit_inlines(
                                    &cell.children,
                                    Marks::default(),
                                    links,
                                    &mut inl,
                                    &mut hoisted,
                                );
                                let mut blocks = vec![paragraph(inl)];
                                blocks.extend(hoisted);
                                element(if head { "th" } else { "td" }, blocks)
                            })
                            .collect();
                        Some(element("tr", cells))
                    })
                    .collect();
                if !rows.is_empty() {
                    out.push(element("table", rows));
                }
            }
            K::Rule => out.push(void("hr", json!({}))),
            K::DisplayMath(tex) => {
                out.push(void("equation", json!({ "texExpression": tex.trim() })))
            }
            _ => emit_blocks(&n.children, links, depth, out),
        }
    }
    flush(&mut run, out);
}

fn emit_item(
    item: &N,
    style: &str,
    task: Option<bool>,
    start: Option<u64>,
    depth: u64,
    links: &dyn Links,
    out: &mut Vec<Value>,
) {
    // The item's own line: its leading inline run, or its first paragraph.
    let mut first: Vec<N> = Vec::new();
    let mut rest: &[N] = &item.children;
    let lead = item
        .children
        .iter()
        .take_while(|c| is_inline(&c.kind))
        .count();
    if lead > 0 {
        first = item.children[..lead].to_vec();
        rest = &item.children[lead..];
    } else if let Some(p) = item.children.first().filter(|c| matches!(c.kind, K::Para)) {
        first = p.children.clone();
        rest = &item.children[1..];
    }
    let mut inl = Vec::new();
    let mut hoisted = Vec::new();
    emit_inlines(&first, Marks::default(), links, &mut inl, &mut hoisted);
    let mut m = Map::new();
    m.insert("type".into(), json!("p"));
    m.insert("indent".into(), json!(depth));
    m.insert("listStyleType".into(), json!(style));
    if let Some(checked) = task {
        m.insert("checked".into(), json!(checked));
    }
    // Always set on an ordered list's first item: two lists in a row
    // are one run of paragraphs, so numbering must restart explicitly.
    if let Some(s) = start {
        m.insert("listStart".into(), json!(s));
    }
    out.push(with_children(m, inl));
    out.extend(hoisted);
    for child in rest {
        match child.kind {
            // A continuation paragraph of the item: indented, no marker.
            K::Para => {
                let mut inl = Vec::new();
                let mut hoisted = Vec::new();
                emit_inlines(
                    &child.children,
                    Marks::default(),
                    links,
                    &mut inl,
                    &mut hoisted,
                );
                let mut m = Map::new();
                m.insert("type".into(), json!("p"));
                m.insert("indent".into(), json!(depth));
                out.push(with_children(m, inl));
                out.extend(hoisted);
            }
            _ => emit_blocks(std::slice::from_ref(child), links, depth, out),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::export_markdown::{self, LinkResolver};
    use std::collections::HashMap;

    struct Map_(HashMap<String, Target>);
    impl Links for Map_ {
        fn resolve(&self, href: &str) -> Option<Target> {
            self.0.get(href).cloned().or_else(|| {
                href.starts_with("http")
                    .then(|| Target::External(href.to_string()))
            })
        }
    }
    fn none() -> Map_ {
        Map_(HashMap::new())
    }

    struct NoLinks;
    impl LinkResolver for NoLinks {
        fn file(&self, _: Uuid) -> Option<String> {
            None
        }
        fn block(&self, _: Uuid) -> Option<(String, String)> {
            None
        }
    }

    fn round_trip(md: &str) -> String {
        let nodes = to_nodes(md, &none());
        export_markdown::to_markdown(&Value::Array(nodes), &NoLinks)
    }

    #[test]
    fn common_markdown_survives_a_round_trip_through_the_export() {
        let md = "## Plan\n\nSome **bold**, *italic*, ~~gone~~ and `code`.\n\n- one\n- two\n  - nested\n\nSteps:\n\n1. first\n2. second\n\nChecklist:\n\n- [x] done\n- [ ] todo\n\n> quoted\n\n---\n\n```rust\nfn main() {}\n```\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n";
        assert_eq!(round_trip(md), md);
    }

    #[test]
    fn text_is_never_dropped() {
        let md =
            "<aside>\nCallout text\n</aside>\n\nA footnote[^1] and <span>inline html</span>.\n";
        let out = round_trip(md);
        assert!(out.contains("Callout text"), "{out}");
        assert!(out.contains("inline html"), "{out}");
        assert!(out.contains("footnote"), "{out}");
    }

    #[test]
    fn a_lone_link_to_a_page_becomes_a_page_link_and_inline_links_point_at_the_app() {
        let page = Uuid::new_v4();
        let db = Uuid::new_v4();
        let file = Uuid::new_v4();
        let links = Map_(HashMap::from([
            ("Sub%20abc.md".to_string(), Target::Page(page)),
            ("Tasks.csv".to_string(), Target::Database(db)),
            (
                "doc.pdf".to_string(),
                Target::File {
                    id: file,
                    name: "doc.pdf".into(),
                    image: false,
                },
            ),
            (
                "pic.png".to_string(),
                Target::File {
                    id: file,
                    name: "pic.png".into(),
                    image: true,
                },
            ),
        ]));
        let md = "[Sub](Sub%20abc.md)\n\n[Tasks](Tasks.csv)\n\n[doc.pdf](doc.pdf)\n\nSee [the sub page](Sub%20abc.md) and [gone](missing.md).\n\n![a picture](pic.png)\n";
        let nodes = to_nodes(md, &links);
        assert_eq!(nodes[0]["type"], "page_link");
        assert_eq!(nodes[0]["pageId"], page.to_string());
        assert_eq!(nodes[1]["type"], "database_view");
        assert_eq!(nodes[1]["collectionId"], db.to_string());
        assert_eq!(nodes[2]["type"], "file");
        assert_eq!(nodes[2]["url"], format!("/api/files/{file}"));
        let inline = &nodes[3]["children"];
        assert_eq!(inline[1]["type"], "a");
        assert_eq!(inline[1]["url"], format!("/page/{page}"));
        // An unresolved link keeps its text, loses the link.
        assert!(
            inline
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n["text"] == "gone")
        );
        assert_eq!(nodes[4]["type"], "img");
        assert_eq!(nodes[4]["caption"][0]["text"], "a picture");
    }

    #[test]
    fn title_and_notion_property_lines_are_split_off() {
        let md = "\u{feff}# Buy milk\n\nStatus: Done\nDue: September 25, 2026\n\nNote: this line is body text.\n";
        let (title, body) = split_title(md);
        assert_eq!(title.as_deref(), Some("Buy milk"));
        let (props, rest) = split_property_lines(body, |k| k == "Status" || k == "Due");
        assert_eq!(
            props,
            vec![
                ("Status".into(), "Done".into()),
                ("Due".into(), "September 25, 2026".into())
            ]
        );
        assert!(rest.contains("Note: this line is body text."));
    }

    #[test]
    fn an_empty_document_is_one_empty_paragraph() {
        let nodes = to_nodes("", &none());
        assert_eq!(
            nodes,
            vec![json!({"type": "p", "children": [{"text": ""}]})]
        );
    }
}
