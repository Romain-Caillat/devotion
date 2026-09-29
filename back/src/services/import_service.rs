//! platform/import-existing-data — bring an existing workspace in.
//!
//! Sources, most common first:
//! - a **Notion export** ("Markdown & CSV", with sub-pages): a zip of
//!   `Title <32-hex id>.md` pages, `Title <id>.csv` databases, a folder
//!   beside each page holding its sub-pages and attachments, and a folder
//!   beside each database holding the entries' bodies;
//! - any **zip of Markdown / CSV** (a notes folder): same rules, folders
//!   without a page of their own become pages;
//! - a single **`.md`** (one page) or **`.csv`** (one database).
//!
//! Two calls, both stateless (the file is sent again the second time):
//! `preview` returns what would be created (tree, databases with every
//! column's guessed type, problems already visible); `run` creates it
//! with the user's choices (title column, type or skip per column) and
//! returns a report of what was created and what could not be.
//!
//! Everything goes through the ordinary services, as the importer:
//! pages and databases are created owned by them (`set_owner_on_create`,
//! entries inherit), titles and bodies are written through
//! `update_block_properties` (validation + page history), columns
//! through `add_property`, rows through `create_entry`, attachments
//! through `store_file` (type allowlist, size limit, disk guard).
//!
//! **Replay creates no duplicates.** Each source item has a stable key
//! (the Notion id when there is one, else its path; a CSV row without a
//! page of its own is keyed by its title and rank among equal titles;
//! an attachment by its content hash). `import_sources` remembers which
//! block or file each key became, per user. On replay an item whose
//! block still exists and is still writable by the importer is left
//! untouched (edits made since in Devotion survive) and new children
//! are added under it; an item whose block is in the trash is skipped
//! and reported; an item whose block is gone is created again.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

use devotion_shared::models::property::{Property, PropertyType, SelectOption};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::{blocks, files, imports};
use crate::error::{AppError, Refusal};
use crate::services::import_markdown::{self, Links, Target};
use crate::services::import_source::{self, Format, Source, TempFile};
use crate::services::import_table::{self, ColumnType, Table};
use crate::services::permission_service::{PermissionGraph, Relation};
use crate::services::{block_service, collection_service, file_service};

/// Problems listed in a report; the rest are counted.
const MAX_PROBLEMS: usize = 500;
/// Columns a database holds (`collection_service`), its Title included.
const MAX_COLUMNS: usize = 100;
const MAX_COLUMN_NAME_CHARS: usize = 128;
const MAX_TITLE_CHARS: usize = 512;
/// Pages and databases listed in the preview's tree.
const MAX_TREE_NODES: usize = 500;
const SAMPLES: usize = 3;
/// Pages and tables held in memory while an import runs, together.
const MAX_TEXT_TOTAL: usize = 256 * 1024 * 1024;

// ---------------------------------------------------------------------
// Wire shapes
// ---------------------------------------------------------------------

/// The user's choices, sent with `run` (and optionally `preview`, which
/// then shows their effect). Keyed by the database `key` of the preview.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ImportOptions {
    #[serde(default)]
    pub databases: HashMap<String, DatabaseOptions>,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DatabaseOptions {
    /// Index of the column that holds each entry's title (default: the
    /// first).
    #[serde(default)]
    pub title_column: Option<usize>,
    #[serde(default)]
    pub columns: Vec<ColumnOption>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ColumnOption {
    pub index: usize,
    /// A column type (`text`, `number`, `date`, `boolean`, `select`,
    /// `multi-select`, `file`) or `skip`.
    #[serde(rename = "type")]
    pub column_type: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Problem {
    /// Where in the source (a file path, or `path › row`).
    pub path: String,
    /// polish-errors-lang — what happened, as a stable code the screen
    /// translates (`IMPORT_*`), with the values its text needs. A
    /// problem caused by a refusal from elsewhere (a column the database
    /// refused) carries that refusal's code as `reasonCode`.
    pub code: &'static str,
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub params: Map<String, Value>,
    /// The same in English, for logs and support.
    pub message: String,
}

/// A problem caused by a refusal: `code`, with the refusal's own code
/// and values as the reason.
fn because(code: &'static str, what: &str, err: &Refusal) -> Refusal {
    let mut r = Refusal::new(code, format!("{what}: {}", err.message)).with("reasonCode", err.code);
    for (k, v) in &err.params {
        r.params.entry(k.clone()).or_insert_with(|| v.clone());
    }
    r
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    /// `notion`, `archive`, `markdown` or `csv`.
    pub format: &'static str,
    pub pages: usize,
    pub entries: usize,
    pub files: usize,
    /// Items a previous import of this user already brought in: a run
    /// leaves them as they are.
    pub already_imported: usize,
    pub tree: Vec<TreeNode>,
    pub tree_truncated: bool,
    pub databases: Vec<DatabasePreview>,
    pub problems: Vec<Problem>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeNode {
    pub title: String,
    /// `page` or `database`.
    pub kind: &'static str,
    /// Entries, for a database.
    pub rows: usize,
    pub children: Vec<TreeNode>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DatabasePreview {
    pub key: String,
    pub title: String,
    pub path: String,
    pub rows: usize,
    pub title_column: usize,
    pub columns: Vec<ColumnPreview>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnPreview {
    pub index: usize,
    pub name: String,
    pub inferred_type: ColumnType,
    /// What a run will do with the options given: a type, or `skip`.
    #[serde(rename = "type")]
    pub column_type: String,
    pub samples: Vec<String>,
}

#[derive(Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub pages: usize,
    pub databases: usize,
    pub entries: usize,
    pub files: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub created: Counts,
    pub already_imported: usize,
    pub problems: Vec<Problem>,
    /// Problems beyond the listed ones.
    pub more_problems: usize,
    /// The top-level pages and databases of this import (created or
    /// found again), to open one.
    pub roots: Vec<Uuid>,
}

// ---------------------------------------------------------------------
// Plan: what the source holds, independent of the database.
// ---------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Page,
    Database,
    Entry,
}

struct Doc {
    kind: Kind,
    key: String,
    title: String,
    /// Source path (the page's Markdown, the database's CSV, or the
    /// folder of a folder page) — used in problems.
    path: String,
    parent: Option<usize>,
    children: Vec<usize>,
    /// Source file index of the Markdown body.
    md: Option<usize>,
    /// Database: index into `Plan::tables`.
    table: Option<usize>,
    /// Entry: its row in the parent's table.
    row: Option<usize>,
    /// Files in this page's folder that nothing links to: attached at
    /// the end of the page so nothing is lost.
    loose_files: Vec<usize>,
}

struct TablePlan {
    table: Table,
    /// Folder of the CSV, for resolving file cells.
    dir: String,
    title_column: usize,
    /// Per source column: the type a run uses, or `None` to skip.
    chosen: Vec<Option<ColumnType>>,
    inferred: Vec<ColumnType>,
}

#[derive(Clone, Copy)]
enum Resolved {
    Doc(usize),
    File(usize),
}

pub struct Plan {
    format: &'static str,
    docs: Vec<Doc>,
    roots: Vec<usize>,
    tables: Vec<TablePlan>,
    texts: HashMap<usize, String>,
    by_path: HashMap<String, Resolved>,
    file_paths: Vec<String>,
    problems: Vec<Problem>,
}

#[derive(Default)]
struct Dir {
    files: Vec<usize>,
    dirs: BTreeMap<String, Dir>,
}

fn ext(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default()
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn stem(path: &str) -> &str {
    let name = file_name(path);
    name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name)
}

fn parent_dir(path: &str) -> &str {
    path.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

/// The Notion id at the end of a name (`Title 0123…cdef`), if any.
fn notion_id(name: &str) -> Option<&str> {
    let (_, id) = name.rsplit_once(' ').unwrap_or(("", name));
    (id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())).then_some(id)
}

/// A readable title from a file or folder name: Notion's id removed.
fn title_of(name: &str) -> String {
    let t = match notion_id(name) {
        Some(id) => name[..name.len() - id.len()].trim_end(),
        None => name,
    };
    normalize_title(t)
}

fn normalize_title(t: &str) -> String {
    let t: String = t
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_TITLE_CHARS)
        .collect();
    t.trim().to_string()
}

fn key_for(path: &str, name: &str) -> String {
    match notion_id(name) {
        Some(id) => format!("notion:{}", id.to_lowercase()),
        None => format!("path:{path}"),
    }
}

/// Decode `%xx` escapes (links in Notion exports are percent-encoded).
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(
                std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("zz"),
                16,
            )
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

enum Href {
    External(String),
    Path(String),
    Nothing,
}

/// A link destination as written in a file of folder `base`, resolved
/// to an archive path (normalised), or kept as an external link.
fn classify_href(base: &str, href: &str) -> Href {
    let href = href.trim();
    let lower = href.to_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || lower.starts_with("tel:")
    {
        return Href::External(href.to_string());
    }
    if href.contains("://") || lower.starts_with("javascript:") || lower.starts_with("data:") {
        return Href::Nothing;
    }
    let target = href.split(['#', '?']).next().unwrap_or("");
    if target.is_empty() {
        return Href::Nothing;
    }
    let decoded = percent_decode(target);
    let mut parts: Vec<&str> = if decoded.starts_with('/') {
        Vec::new()
    } else {
        base.split('/').filter(|p| !p.is_empty()).collect()
    };
    for c in decoded.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Href::Nothing;
                }
            }
            c => parts.push(c),
        }
    }
    Href::Path(parts.join("/"))
}

impl Plan {
    fn problem(&mut self, path: impl Into<String>, r: Refusal) {
        self.problems.push(Problem {
            path: path.into(),
            code: r.code,
            params: r.params,
            message: r.message,
        });
    }

    fn push_doc(&mut self, doc: Doc) -> usize {
        let id = self.docs.len();
        match doc.parent {
            Some(p) => self.docs[p].children.push(id),
            None => self.roots.push(id),
        }
        self.docs.push(doc);
        id
    }

    fn resolve_path(&self, base: &str, href: &str) -> Option<Resolved> {
        match classify_href(base, href) {
            Href::Path(p) => self.by_path.get(&p).copied(),
            _ => None,
        }
    }

    /// Paths of file cells: the whole cell, else each comma-separated part.
    fn file_cell(&self, dir: &str, raw: &str) -> Vec<usize> {
        let raw = raw.trim();
        if let Some(Resolved::File(f)) = self.resolve_path(dir, raw) {
            return vec![f];
        }
        let parts: Vec<Option<usize>> = raw
            .split(',')
            .map(|p| match self.resolve_path(dir, p.trim()) {
                Some(Resolved::File(f)) => Some(f),
                _ => None,
            })
            .collect();
        if parts.iter().all(Option::is_some) {
            parts.into_iter().flatten().collect()
        } else {
            Vec::new()
        }
    }
}

/// Read the source and lay out what it holds. Blocking.
pub fn build_plan(src: &mut Source, options: &ImportOptions) -> Result<Plan, AppError> {
    let mut plan = Plan {
        format: match src.format {
            Format::Markdown => "markdown",
            Format::Csv => "csv",
            Format::Zip => {
                if src.files.iter().any(|f| notion_id(stem(&f.path)).is_some()) {
                    "notion"
                } else {
                    "archive"
                }
            }
        },
        docs: Vec::new(),
        roots: Vec::new(),
        tables: Vec::new(),
        texts: HashMap::new(),
        by_path: HashMap::new(),
        file_paths: src.files.iter().map(|f| f.path.clone()).collect(),
        problems: Vec::new(),
    };

    // Read every page and table up front (bounded), index the rest.
    let mut csvs: HashMap<usize, Table> = HashMap::new();
    let mut text_total: usize = 0;
    for i in 0..src.files.len() {
        let path = src.files[i].path.clone();
        let e = ext(&path);
        let is_text = e == "md"
            || e == "markdown"
            || e == "csv"
            || (src.format == Format::Markdown && e == "txt");
        if !is_text {
            plan.by_path.insert(path, Resolved::File(i));
            continue;
        }
        let read = src.read(i, import_source::MAX_TEXT_BYTES)?;
        text_total += read.as_ref().map_or(0, Vec::len);
        if text_total > MAX_TEXT_TOTAL {
            return Err(AppError::refused(
                "IMPORT_TOO_LARGE_TEXT",
                "The import is too large: its pages and tables exceed 256 MB of text; import it in parts",
            ));
        }
        match read {
            None => plan.problem(
                &path,
                Refusal::new("IMPORT_FILE_TOO_LARGE", "Larger than 10 MB: not imported")
                    .with("maxMb", 10),
            ),
            Some(bytes) if e == "csv" => match import_table::parse_csv(&bytes) {
                Ok(t) => {
                    if t.truncated > 0 {
                        plan.problem(
                            &path,
                            Refusal::new(
                                "IMPORT_ROWS_TRUNCATED",
                                format!(
                                    "Only the first {} rows were read; {} more were left out",
                                    import_table::MAX_ROWS,
                                    t.truncated
                                ),
                            )
                            .with("max", import_table::MAX_ROWS)
                            .with("count", t.truncated),
                        );
                    }
                    csvs.insert(i, t);
                }
                // The CSV codes say "not imported" themselves.
                Err(e) => plan.problem(
                    &path,
                    Refusal {
                        message: format!("Not imported: {}", e.message),
                        ..e
                    },
                ),
            },
            Some(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
                let text = text.strip_prefix('\u{feff}').unwrap_or(&text).to_string();
                plan.texts.insert(i, text);
            }
        }
    }

    let single = src.format != Format::Zip;
    let mut root = Dir::default();
    for (i, f) in src.files.iter().enumerate() {
        let mut dir = &mut root;
        let mut comps: Vec<&str> = f.path.split('/').collect();
        comps.pop();
        for c in comps {
            dir = dir.dirs.entry(c.to_string()).or_default();
        }
        dir.files.push(i);
    }
    // An archive holding one folder (a zipped folder): its content is
    // the workspace.
    while root.files.is_empty() && root.dirs.len() == 1 {
        let (_, only) = root.dirs.pop_first().expect("one");
        root = only;
    }

    let mut ctx = Walk {
        csvs,
        options,
        single,
    };
    walk(&mut plan, &mut ctx, root, None);

    // Loose files: those nothing links to.
    let mut referenced: HashSet<usize> = HashSet::new();
    for doc in &plan.docs {
        if let Some(md) = doc.md
            && let Some(text) = plan.texts.get(&md)
        {
            let base = parent_dir(&plan.file_paths[md]).to_string();
            for href in import_markdown::hrefs(text) {
                if let Some(Resolved::File(f)) = plan.resolve_path(&base, &href) {
                    referenced.insert(f);
                }
            }
        }
    }
    for t in &plan.tables {
        for (col, ty) in t.chosen.iter().enumerate() {
            if *ty == Some(ColumnType::File) {
                for row in &t.table.rows {
                    referenced.extend(plan.file_cell(&t.dir, &row[col]));
                }
            }
        }
    }
    for doc in &mut plan.docs {
        doc.loose_files.retain(|f| !referenced.contains(f));
    }

    // Keys must be unique within an import, or two items would share one
    // record and a replay would hang children under the wrong block.
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut clashes = Vec::new();
    for (i, doc) in plan.docs.iter_mut().enumerate() {
        let n = seen.entry(doc.key.clone()).or_insert(0);
        *n += 1;
        if *n > 1 {
            doc.key = format!("{}#dup{n}", doc.key);
            clashes.push(i);
        }
    }
    for i in clashes {
        let path = plan.docs[i].path.clone();
        plan.problem(
            path,
            Refusal::new(
                "IMPORT_SHARED_IDENTIFIER",
                "Shares its identifier with another item of the export: imported separately",
            ),
        );
    }
    Ok(plan)
}

struct Walk<'a> {
    csvs: HashMap<usize, Table>,
    options: &'a ImportOptions,
    single: bool,
}

fn page_title(plan: &Plan, md: usize) -> Option<String> {
    let text = plan.texts.get(&md)?;
    import_markdown::split_title(text)
        .0
        .map(|t| normalize_title(&t))
}

/// Take the folder paired with a page or database file: same name, or
/// same title once Notion's id is removed.
fn take_folder(dir: &mut Dir, file_stem: &str) -> Option<(String, Dir)> {
    if let Some(d) = dir.dirs.remove(file_stem) {
        return Some((file_stem.to_string(), d));
    }
    take_folder_by_title(dir, file_stem)
}

fn take_folder_by_title(dir: &mut Dir, file_stem: &str) -> Option<(String, Dir)> {
    let title = title_of(file_stem);
    let matches: Vec<String> = dir
        .dirs
        .keys()
        .filter(|k| title_of(k) == title)
        .cloned()
        .collect();
    if let [only] = matches.as_slice() {
        let d = dir.dirs.remove(only).expect("listed");
        return Some((only.clone(), d));
    }
    None
}

fn walk(plan: &mut Plan, ctx: &mut Walk, mut dir: Dir, parent: Option<usize>) {
    let files = std::mem::take(&mut dir.files);
    let mut pages = Vec::new();
    let mut tables = Vec::new();
    let mut others = Vec::new();
    for f in files {
        let path = &plan.file_paths[f];
        match ext(path).as_str() {
            "md" | "markdown" => pages.push(f),
            "txt" if ctx.single => pages.push(f),
            "csv" => tables.push(f),
            _ => others.push(f),
        }
    }
    // Notion writes a database twice: `X.csv` (the current view) and
    // `X_all.csv` (every row). Keep the full one.
    let all_stems: HashSet<String> = tables
        .iter()
        .filter_map(|&f| {
            stem(&plan.file_paths[f])
                .strip_suffix("_all")
                .map(str::to_string)
        })
        .collect();
    let mut alias: HashMap<String, usize> = HashMap::new();
    tables.retain(|&f| {
        let path = plan.file_paths[f].clone();
        if all_stems.contains(stem(&path)) {
            alias.insert(path, f);
            false
        } else {
            true
        }
    });

    // Pair folders by exact name first, then by title among the folders
    // left: a page must never take the folder of a database that merely
    // shares its title.
    let pages: Vec<usize> = pages
        .into_iter()
        .filter(|f| plan.texts.contains_key(f))
        .collect();
    let mut stems: Vec<(usize, String)> = pages
        .iter()
        .map(|&f| (f, stem(&plan.file_paths[f]).to_string()))
        .collect();
    stems.extend(tables.iter().map(|&f| {
        let st = stem(&plan.file_paths[f]);
        (f, st.strip_suffix("_all").unwrap_or(st).to_string())
    }));
    let mut folders: HashMap<usize, Dir> = HashMap::new();
    for (f, st) in &stems {
        if let Some(d) = dir.dirs.remove(st) {
            folders.insert(*f, d);
        }
    }
    for (f, st) in &stems {
        if !folders.contains_key(f)
            && let Some((_, d)) = take_folder_by_title(&mut dir, st)
        {
            folders.insert(*f, d);
        }
    }

    for f in pages {
        let path = plan.file_paths[f].clone();
        let st = stem(&path).to_string();
        let title = page_title(plan, f).unwrap_or_else(|| title_of(&st));
        let key = if ctx.single {
            format!("file:{}", file_name(&path))
        } else {
            key_for(&path, &st)
        };
        let id = plan.push_doc(Doc {
            kind: Kind::Page,
            key,
            title,
            path: path.clone(),
            parent,
            children: Vec::new(),
            md: Some(f),
            table: None,
            row: None,
            loose_files: Vec::new(),
        });
        plan.by_path.insert(path, Resolved::Doc(id));
        if let Some(folder) = folders.remove(&f) {
            walk(plan, ctx, folder, Some(id));
        }
    }

    for f in tables {
        let Some(table) = ctx.csvs.remove(&f) else {
            continue;
        };
        let path = plan.file_paths[f].clone();
        let st = stem(&path)
            .strip_suffix("_all")
            .unwrap_or(stem(&path))
            .to_string();
        // A single table is keyed by its name and its columns: another
        // file that happens to share the name is another database.
        let key = if ctx.single {
            let digest = Sha256::digest(table.headers.join("\u{1f}").as_bytes());
            format!("file:{}#{}", file_name(&path), &hex(&digest)[..12])
        } else {
            key_for(&path.replace("_all.csv", ".csv"), &st)
        };
        let db = add_database(plan, ctx, &key, &st, &path, table, parent);
        plan.by_path.insert(path.clone(), Resolved::Doc(db));
        let plain = format!("{}/{st}.csv", parent_dir(&path))
            .trim_start_matches('/')
            .to_string();
        plan.by_path.insert(plain, Resolved::Doc(db));
        if let Some(folder) = folders.remove(&f) {
            walk_database_folder(plan, ctx, folder, db, parent);
        }
    }
    for (path, _) in alias {
        let st = stem(&path).to_string();
        let full = format!("{}/{st}_all.csv", parent_dir(&path))
            .trim_start_matches('/')
            .to_string();
        if let Some(r) = plan.by_path.get(&full).copied() {
            plan.by_path.insert(path, r);
        }
    }

    // Folders without a page of their own become pages.
    for (name, folder) in std::mem::take(&mut dir.dirs) {
        let sample = folder.files.first().map(|&f| plan.file_paths[f].clone());
        let path = match sample {
            Some(p) => parent_dir(&p).to_string(),
            None => name.clone(),
        };
        let id = plan.push_doc(Doc {
            kind: Kind::Page,
            key: format!("{}/", key_for(&path, &name)),
            title: title_of(&name),
            path,
            parent,
            children: Vec::new(),
            md: None,
            table: None,
            row: None,
            loose_files: Vec::new(),
        });
        walk(plan, ctx, folder, Some(id));
    }

    for f in others {
        match parent.filter(|p| plan.docs[*p].kind != Kind::Database) {
            Some(p) => plan.docs[p].loose_files.push(f),
            None => {
                let path = plan.file_paths[f].clone();
                // Linked from a page elsewhere, it is still imported there.
                plan.problem(
                    path,
                    Refusal::new(
                        "IMPORT_NOT_IN_A_PAGE",
                        "Not inside any page: imported only where a page links to it",
                    ),
                );
            }
        }
    }
}

fn add_database(
    plan: &mut Plan,
    ctx: &Walk,
    key: &str,
    st: &str,
    path: &str,
    table: Table,
    parent: Option<usize>,
) -> usize {
    let opts = ctx.options.databases.get(key);
    let width = table.headers.len();
    let title_column = opts
        .and_then(|o| o.title_column)
        .filter(|c| *c < width)
        .unwrap_or(0);
    let dir = parent_dir(path).to_string();
    // Inference needs the file index to recognise file cells.
    let mut inferred = Vec::with_capacity(width);
    for col in 0..width {
        let ty = import_table::infer(table.rows.iter().map(|r| r[col].as_str()), |v| {
            !plan_file_cell(plan, &dir, v).is_empty()
        });
        inferred.push(ty);
    }
    let mut chosen: Vec<Option<ColumnType>> = inferred.iter().map(|t| Some(*t)).collect();
    if let Some(o) = opts {
        for c in &o.columns {
            if c.index < width {
                chosen[c.index] = if c.column_type == "skip" {
                    None
                } else {
                    ColumnType::from_wire(&c.column_type).or(chosen[c.index])
                };
            }
        }
    }
    chosen[title_column] = Some(ColumnType::Text);
    let rows = table.rows.len();
    let t = plan.tables.len();
    plan.tables.push(TablePlan {
        table,
        dir,
        title_column,
        chosen,
        inferred,
    });
    let db = plan.push_doc(Doc {
        kind: Kind::Database,
        key: key.to_string(),
        title: title_of(st),
        path: path.to_string(),
        parent,
        children: Vec::new(),
        md: None,
        table: Some(t),
        row: None,
        loose_files: Vec::new(),
    });
    // One entry per row. Keyed by title and rank among equal titles
    // until a page of its own (with a Notion id) is found below.
    let mut rank: HashMap<String, usize> = HashMap::new();
    for row in 0..rows {
        let title = normalize_title(&plan.tables[t].table.rows[row][title_column]);
        let n = rank.entry(title.to_lowercase()).or_insert(0);
        *n += 1;
        let entry_key = format!("{key}#row:{}#{n}", title.to_lowercase());
        plan.push_doc(Doc {
            kind: Kind::Entry,
            key: entry_key,
            title,
            path: format!("{path} › row {}", row + 2),
            parent: Some(db),
            children: Vec::new(),
            md: None,
            table: None,
            row: Some(row),
            loose_files: Vec::new(),
        });
    }
    db
}

fn plan_file_cell(plan: &Plan, dir: &str, raw: &str) -> Vec<usize> {
    plan.file_cell(dir, raw)
}

/// A database's folder: the entries' bodies (`Row <id>.md`, matched to
/// rows by title), their sub-pages, and attachments of file columns.
fn walk_database_folder(
    plan: &mut Plan,
    ctx: &mut Walk,
    mut dir: Dir,
    db: usize,
    db_parent: Option<usize>,
) {
    let files = std::mem::take(&mut dir.files);
    let entries: Vec<usize> = plan.docs[db].children.clone();
    let mut unclaimed: Vec<usize> = entries
        .iter()
        .copied()
        .filter(|&e| plan.docs[e].md.is_none())
        .collect();
    let mut others = Vec::new();
    for f in files {
        let path = plan.file_paths[f].clone();
        if !matches!(ext(&path).as_str(), "md" | "markdown") {
            others.push(f);
            continue;
        }
        if !plan.texts.contains_key(&f) {
            continue;
        }
        let st = stem(&path).to_string();
        let title = page_title(plan, f).unwrap_or_else(|| title_of(&st));
        let found = unclaimed
            .iter()
            .position(|&e| plan.docs[e].title.to_lowercase() == title.to_lowercase());
        let entry = match found {
            Some(pos) => {
                let e = unclaimed.remove(pos);
                if notion_id(&st).is_some() {
                    plan.docs[e].key = key_for(&path, &st);
                }
                plan.docs[e].md = Some(f);
                e
            }
            // A page of the database missing from the table (a filtered
            // view was exported): an entry with no cells.
            None => plan.push_doc(Doc {
                kind: Kind::Entry,
                key: key_for(&path, &st),
                title,
                path: path.clone(),
                parent: Some(db),
                children: Vec::new(),
                md: Some(f),
                table: None,
                row: None,
                loose_files: Vec::new(),
            }),
        };
        plan.by_path.insert(path, Resolved::Doc(entry));
        if let Some((_, folder)) = take_folder(&mut dir, &st) {
            walk(plan, ctx, folder, Some(entry));
        }
    }
    // Other folders (attachments of file columns, stray pages): pages
    // and files go under the database's parent.
    for (_, folder) in std::mem::take(&mut dir.dirs) {
        walk_files_only(plan, ctx, folder, db_parent);
    }
    for f in others {
        if let Some(p) = db_parent {
            plan.docs[p].loose_files.push(f);
        }
    }
}

/// A folder under a database: attachment folders are common there, so
/// a folder is only a page when it holds pages.
fn walk_files_only(plan: &mut Plan, ctx: &mut Walk, dir: Dir, parent: Option<usize>) {
    fn has_pages(plan: &Plan, d: &Dir) -> bool {
        d.files
            .iter()
            .any(|&f| matches!(ext(&plan.file_paths[f]).as_str(), "md" | "markdown" | "csv"))
            || d.dirs.values().any(|c| has_pages(plan, c))
    }
    if has_pages(plan, &dir) {
        walk(plan, ctx, dir, parent);
        return;
    }
    fn files_of(d: Dir, out: &mut Vec<usize>) {
        out.extend(d.files);
        for (_, c) in d.dirs {
            files_of(c, out);
        }
    }
    let mut all = Vec::new();
    files_of(dir, &mut all);
    if let Some(p) = parent {
        plan.docs[p].loose_files.extend(all);
    }
}

// ---------------------------------------------------------------------
// Preview
// ---------------------------------------------------------------------

/// Existing mappings whose target the importer can still write, and
/// those whose block sits in the trash.
struct Known {
    live: HashMap<String, Uuid>,
    trashed: HashSet<String>,
}

async fn known(
    pool: &PgPool,
    graph: &PermissionGraph,
    user_id: Uuid,
    keys: Vec<String>,
) -> Result<Known, AppError> {
    let found = imports::find(pool, user_id, &keys).await?;
    let block_ids: Vec<Uuid> = found
        .values()
        .filter(|(k, _)| k == "block")
        .map(|(_, id)| *id)
        .collect();
    let states = imports::block_states(pool, &block_ids).await?;
    let mut live = HashMap::new();
    let mut trashed = HashSet::new();
    for (key, (kind, id)) in found {
        if kind != "block" {
            continue;
        }
        match states.get(&id) {
            Some(true) if graph.can_access(user_id, id, Relation::Editor).await => {
                live.insert(key, id);
            }
            Some(false) if graph.can_access(user_id, id, Relation::Editor).await => {
                trashed.insert(key);
            }
            // Gone, or no longer the importer's to write: created again.
            _ => {}
        }
    }
    Ok(Known { live, trashed })
}

pub async fn preview(
    pool: &PgPool,
    graph: &PermissionGraph,
    user_id: Uuid,
    plan: &Plan,
) -> Result<ImportPreview, AppError> {
    let keys: Vec<String> = plan.docs.iter().map(|d| d.key.clone()).collect();
    let known = known(pool, graph, user_id, keys).await?;
    let already_imported = plan
        .docs
        .iter()
        .filter(|d| known.live.contains_key(&d.key))
        .count();

    let mut budget = MAX_TREE_NODES;
    fn node(plan: &Plan, i: usize, budget: &mut usize) -> Option<TreeNode> {
        if *budget == 0 {
            return None;
        }
        *budget -= 1;
        let d = &plan.docs[i];
        let rows = d
            .children
            .iter()
            .filter(|&&c| plan.docs[c].kind == Kind::Entry)
            .count();
        let children = d
            .children
            .iter()
            .filter(|&&c| plan.docs[c].kind != Kind::Entry)
            .filter_map(|&c| node(plan, c, budget))
            .collect();
        Some(TreeNode {
            title: d.title.clone(),
            kind: if d.kind == Kind::Database {
                "database"
            } else {
                "page"
            },
            rows,
            children,
        })
    }
    let tree: Vec<TreeNode> = plan
        .roots
        .iter()
        .filter_map(|&r| node(plan, r, &mut budget))
        .collect();

    let databases = plan
        .docs
        .iter()
        .filter(|d| d.kind == Kind::Database)
        .map(|d| {
            let t = &plan.tables[d.table.expect("database has a table")];
            DatabasePreview {
                key: d.key.clone(),
                title: d.title.clone(),
                path: d.path.clone(),
                rows: t.table.rows.len(),
                title_column: t.title_column,
                columns: t
                    .table
                    .headers
                    .iter()
                    .enumerate()
                    .map(|(i, h)| ColumnPreview {
                        index: i,
                        name: h.clone(),
                        inferred_type: t.inferred[i],
                        column_type: t.chosen[i]
                            .map(|c| c.wire().to_string())
                            .unwrap_or_else(|| "skip".into()),
                        samples: t
                            .table
                            .rows
                            .iter()
                            .map(|r| r[i].trim())
                            .filter(|v| !v.is_empty())
                            .take(SAMPLES)
                            .map(|v| v.chars().take(80).collect())
                            .collect(),
                    })
                    .collect(),
            }
        })
        .collect();

    let mut problems = plan.problems.clone();
    problems.truncate(MAX_PROBLEMS);
    Ok(ImportPreview {
        format: plan.format,
        pages: plan.docs.iter().filter(|d| d.kind == Kind::Page).count(),
        entries: plan.docs.iter().filter(|d| d.kind == Kind::Entry).count(),
        files: plan
            .by_path
            .values()
            .filter(|r| matches!(r, Resolved::File(_)))
            .count(),
        already_imported,
        tree,
        tree_truncated: budget == 0,
        databases,
        problems,
    })
}

// ---------------------------------------------------------------------
// Run
// ---------------------------------------------------------------------

struct Uploaded {
    id: Uuid,
    name: String,
    image: bool,
}

struct Runner<'a> {
    pool: &'a PgPool,
    graph: &'a PermissionGraph,
    user_id: Uuid,
    source: Arc<Mutex<Source>>,
    plan: &'a Plan,
    ids: Vec<Option<Uuid>>,
    /// Docs created by this run (bodies are written only for those).
    created: Vec<bool>,
    uploads: HashMap<usize, Option<Uploaded>>,
    /// Database schemas, read once per run.
    schemas: HashMap<Uuid, Vec<Property>>,
    /// Columns of an existing database already reported as left out.
    left_out: HashSet<(Uuid, String)>,
    /// Set after the disk filled up: no further upload is attempted.
    uploads_stopped: bool,
    counts: Counts,
    already: usize,
    problems: Vec<Problem>,
    more_problems: usize,
}

fn mime_for(path: &str) -> &'static str {
    match ext(path).as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "bmp" => "image/bmp",
        "pdf" => "application/pdf",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "ogg" => "audio/ogg",
        "csv" => "text/csv",
        "md" | "markdown" => "text/markdown",
        "txt" => "text/plain",
        "json" => "application/json",
        "zip" => "application/zip",
        "doc" => "application/msword",
        "xls" => "application/vnd.ms-excel",
        "ppt" => "application/vnd.ms-powerpoint",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "odp" => "application/vnd.oasis.opendocument.presentation",
        _ => "application/octet-stream",
    }
}

/// A name `store_file` accepts: the last path component, no leading
/// dot, at most 255 bytes.
fn upload_name(path: &str) -> String {
    let name = file_name(path)
        .trim_start_matches('.')
        .replace(['/', '\\'], "_");
    let mut out = String::new();
    for c in name.chars() {
        if out.len() + c.len_utf8() > 255 {
            break;
        }
        out.push(c);
    }
    if out.is_empty() { "file".into() } else { out }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Sanitised, unique column names for a new database, keyed by source
/// column. The Title column already exists; `title` would clash with it.
fn column_names(headers: &[String], include: &[usize]) -> Vec<(usize, String, Option<String>)> {
    let mut taken: HashSet<String> = HashSet::from(["title".to_string()]);
    let mut out = Vec::new();
    for &i in include {
        let base: String = headers[i]
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_COLUMN_NAME_CHARS - 5)
            .collect::<String>()
            .trim()
            .to_string();
        let base = if base.is_empty() {
            format!("Column {}", i + 1)
        } else {
            base
        };
        let mut name = base.clone();
        let mut n = 2;
        while taken.contains(&name.to_lowercase()) {
            name = format!("{base} ({n})");
            n += 1;
        }
        taken.insert(name.to_lowercase());
        let renamed = (name != headers[i].trim()).then(|| name.clone());
        out.push((i, name, renamed));
    }
    out
}

/// The type a stored column accepts from an import, if any.
fn column_type_of(p: &Property) -> Option<ColumnType> {
    let wire = serde_json::to_value(p.property_type).ok()?;
    ColumnType::from_wire(wire.as_str()?)
}

impl Runner<'_> {
    fn problem(&mut self, path: impl Into<String>, r: Refusal) {
        if self.problems.len() < MAX_PROBLEMS {
            self.problems.push(Problem {
                path: path.into(),
                code: r.code,
                params: r.params,
                message: r.message,
            });
        } else {
            self.more_problems += 1;
        }
    }

    async fn read(&self, file: usize, limit: u64) -> Result<Option<Vec<u8>>, AppError> {
        let source = self.source.clone();
        tokio::task::spawn_blocking(move || source.lock().expect("source lock").read(file, limit))
            .await
            .map_err(|e| AppError::internal("import: reader task", e))?
    }

    /// Upload an attached file once per run, and once across runs (by
    /// content hash). `None` when it could not be stored.
    async fn upload(&mut self, file: usize) -> Result<Option<(Uuid, String, bool)>, AppError> {
        if let Some(done) = self.uploads.get(&file) {
            return Ok(done.as_ref().map(|u| (u.id, u.name.clone(), u.image)));
        }
        let path = self.plan.file_paths[file].clone();
        let result = self.upload_uncached(file, &path).await?;
        let out = result.as_ref().map(|u| (u.id, u.name.clone(), u.image));
        self.uploads.insert(file, result);
        Ok(out)
    }

    async fn upload_uncached(
        &mut self,
        file: usize,
        path: &str,
    ) -> Result<Option<Uploaded>, AppError> {
        if self.uploads_stopped {
            self.problem(
                path,
                Refusal::new(
                    "IMPORT_FILE_DISK_FULL",
                    "Not imported: the server ran out of disk space",
                ),
            );
            return Ok(None);
        }
        let Some(bytes) = self.read(file, import_source::MAX_ATTACHMENT_BYTES).await? else {
            self.problem(
                path,
                Refusal::new("IMPORT_FILE_TOO_LARGE", "Larger than 50 MB: not imported")
                    .with("maxMb", 50),
            );
            return Ok(None);
        };
        if bytes.is_empty() {
            self.problem(
                path,
                Refusal::new("IMPORT_FILE_EMPTY", "Empty file: not imported"),
            );
            return Ok(None);
        }
        let key = format!("sha256:{}", hex(&Sha256::digest(&bytes)));
        if let Some((kind, id)) = imports::find(self.pool, self.user_id, std::slice::from_ref(&key))
            .await?
            .remove(&key)
            && kind == "file"
            && let Ok(row) = files::get_file(self.pool, id).await
        {
            return Ok(Some(Uploaded {
                id,
                name: row.filename,
                image: row.mime_type.starts_with("image/"),
            }));
        }
        let name = upload_name(path);
        match file_service::store_file(self.pool, &name, mime_for(path), &bytes).await {
            Ok(row) => {
                imports::upsert(self.pool, self.user_id, &key, "file", row.id).await?;
                self.counts.files += 1;
                Ok(Some(Uploaded {
                    id: row.id,
                    name: row.filename,
                    image: row.mime_type.starts_with("image/"),
                }))
            }
            Err(e) => {
                let Some(r) = e.as_refusal() else {
                    return Err(e);
                };
                if r.code == file_service::DISK_FULL {
                    self.uploads_stopped = true;
                }
                self.problem(path, because("IMPORT_NOT_IMPORTED", "Not imported", &r));
                Ok(None)
            }
        }
    }

    fn order(&self) -> Vec<usize> {
        let mut out = Vec::with_capacity(self.plan.docs.len());
        let mut stack: Vec<usize> = self.plan.roots.iter().rev().copied().collect();
        while let Some(i) = stack.pop() {
            out.push(i);
            stack.extend(self.plan.docs[i].children.iter().rev());
        }
        out
    }

    async fn run(&mut self, known: &Known) -> Result<(), AppError> {
        let order = self.order();
        // Position among siblings, for a stable sidebar order.
        let mut position: HashMap<usize, usize> = HashMap::new();
        for d in &self.plan.docs {
            for (i, c) in d.children.iter().enumerate() {
                position.insert(*c, i);
            }
        }
        for &i in &order {
            let doc = &self.plan.docs[i];
            let parent_id = match doc.parent {
                Some(p) => match self.ids[p] {
                    Some(id) => Some(id),
                    None => continue, // parent skipped or failed: reported there
                },
                None => None,
            };
            if let Some(&id) = known.live.get(&doc.key) {
                self.ids[i] = Some(id);
                self.already += 1;
                continue;
            }
            if known.trashed.contains(&doc.key) {
                let path = doc.path.clone();
                self.problem(
                    path,
                    Refusal::new(
                        "IMPORT_IN_TRASH",
                        "Imported before and now in the trash: left there (restore it, or empty the trash to import it again)",
                    ),
                );
                continue;
            }
            let created = match doc.kind {
                Kind::Page => self.create_page(i, parent_id).await,
                Kind::Database => self.create_database(i, parent_id).await,
                Kind::Entry => {
                    self.create_entry(i, parent_id.expect("an entry has a database"))
                        .await
                }
            };
            match created {
                Ok(id) => {
                    self.ids[i] = Some(id);
                    self.created[i] = true;
                    imports::upsert(self.pool, self.user_id, &self.plan.docs[i].key, "block", id)
                        .await?;
                    if let (Some(pid), true) = (parent_id, self.plan.docs[i].kind != Kind::Entry) {
                        let sort = *position.get(&i).unwrap_or(&0) as f64;
                        blocks::move_block(self.pool, id, Some(pid), sort).await?;
                    }
                }
                Err(e) => {
                    let r = match e {
                        AppError::NotFound(msg) => Refusal::new("NOT_FOUND", msg),
                        e => e.as_refusal().ok_or(e)?,
                    };
                    let path = self.plan.docs[i].path.clone();
                    self.problem(path, because("IMPORT_NOT_IMPORTED", "Not imported", &r));
                }
            }
        }
        // Bodies, once every page has its id (links between pages).
        for &i in &order {
            if self.created[i] {
                self.write_body(i).await?;
            }
        }
        Ok(())
    }

    async fn set_title(&self, id: Uuid, title: &str) -> Result<(), AppError> {
        block_service::update_block_properties(
            self.pool,
            id,
            json!({ "title": title }),
            self.user_id,
        )
        .await?;
        Ok(())
    }

    async fn create_page(&mut self, i: usize, parent: Option<Uuid>) -> Result<Uuid, AppError> {
        let block = match parent {
            None => block_service::create_page(self.pool, self.user_id, self.graph).await?,
            Some(p) => {
                block_service::create_child_page(self.pool, p, self.user_id, self.graph).await?
            }
        };
        self.set_title(block.id, &self.plan.docs[i].title).await?;
        self.counts.pages += 1;
        Ok(block.id)
    }

    async fn create_database(&mut self, i: usize, parent: Option<Uuid>) -> Result<Uuid, AppError> {
        let doc = &self.plan.docs[i];
        let t = &self.plan.tables[doc.table.expect("database has a table")];
        let block =
            collection_service::create_database(self.pool, self.user_id, self.graph, parent)
                .await?;
        self.set_title(block.id, &doc.title).await?;
        self.counts.databases += 1;

        let include: Vec<usize> = (0..t.table.headers.len())
            .filter(|&c| c != t.title_column && t.chosen[c].is_some())
            .collect();
        let named = column_names(&t.table.headers, &include);
        let path = doc.path.clone();
        for (n, (col, name, renamed)) in named.into_iter().enumerate() {
            if n + 1 >= MAX_COLUMNS {
                self.problem(
                    &path,
                    Refusal::new(
                        "IMPORT_COLUMN_LIMIT",
                        format!("Column '{}' not imported: a database holds at most {MAX_COLUMNS} columns", t.table.headers[col]),
                    )
                    .with("column", t.table.headers[col].trim())
                    .with("max", MAX_COLUMNS),
                );
                continue;
            }
            let ty = t.chosen[col].expect("included");
            let options = if ty == ColumnType::Select {
                import_table::select_options(t.table.rows.iter().map(|r| r[col].as_str()))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|o| SelectOption::new(o, None))
                    .collect()
            } else {
                Vec::new()
            };
            let added = collection_service::add_property(
                self.pool,
                block.id,
                &name,
                ty.wire(),
                vec![],
                vec![],
                vec![],
                options,
                None,
                None,
                None,
            )
            .await;
            match added {
                Ok(_) => {
                    if let Some(new_name) = renamed {
                        self.problem(
                            &path,
                            Refusal::new(
                                "IMPORT_COLUMN_RENAMED",
                                format!(
                                    "Column '{}' renamed '{new_name}'",
                                    t.table.headers[col].trim()
                                ),
                            )
                            .with("column", t.table.headers[col].trim())
                            .with("name", new_name),
                        );
                    }
                }
                Err(e) => {
                    let r = e.as_refusal().ok_or(e)?;
                    let column = t.table.headers[col].trim().to_string();
                    let what = format!("Column '{column}' not imported");
                    self.problem(
                        &path,
                        because("IMPORT_COLUMN_NOT_IMPORTED", &what, &r).with("column", column),
                    );
                }
            }
        }
        Ok(block.id)
    }

    async fn create_entry(&mut self, i: usize, db_id: Uuid) -> Result<Uuid, AppError> {
        let doc = &self.plan.docs[i];
        let title = doc.title.clone();
        let path = doc.path.clone();
        let mut values = Map::new();
        if let (Some(row), Some(db_doc)) = (doc.row, doc.parent) {
            let t = &self.plan.tables[self.plan.docs[db_doc].table.expect("database has a table")];
            // The live schema: this run's columns, or those of a database
            // imported before (new source columns are then left out).
            if !self.schemas.contains_key(&db_id) {
                let collection = blocks::get_block(self.pool, db_id).await?;
                let schema = collection_service::parse_schema(&collection.properties)?;
                self.schemas.insert(db_id, schema);
            }
            let schema = self.schemas[&db_id].clone();
            let include: Vec<usize> = (0..t.table.headers.len())
                .filter(|&c| c != t.title_column && t.chosen[c].is_some())
                .collect();
            for (col, name, _) in column_names(&t.table.headers, &include) {
                let prop = schema
                    .iter()
                    .find(|p| p.name.to_lowercase() == name.to_lowercase());
                let Some((prop, ty)) = prop.and_then(|p| column_type_of(p).map(|t| (p, t))) else {
                    // A database imported before, whose columns differ
                    // from the file's now: say what is left out, once.
                    // (A column this run failed to create is reported
                    // where it failed.)
                    if !self.created[db_doc] && self.left_out.insert((db_id, name.clone())) {
                        let db_path = self.plan.docs[db_doc].path.clone();
                        self.problem(
                            db_path,
                            Refusal::new(
                                "IMPORT_COLUMN_LEFT_OUT",
                                format!("Column '{name}' is not in the database imported before: left out"),
                            )
                            .with("column", name.as_str()),
                        );
                    }
                    continue;
                };
                let raw = t.table.rows[row][col].clone();
                let value = if ty == ColumnType::File {
                    if raw.trim().is_empty() {
                        None
                    } else {
                        let dir = t.dir.clone();
                        let found = self.plan.file_cell(&dir, &raw);
                        match found.as_slice() {
                            [] => {
                                self.problem(
                                    &path,
                                    Refusal::new(
                                        "IMPORT_CELL_FILE_NOT_FOUND",
                                        format!(
                                            "Column '{name}': file '{}' not found in the archive",
                                            raw.trim()
                                        ),
                                    )
                                    .with("column", name.as_str())
                                    .with("file", raw.trim()),
                                );
                                None
                            }
                            [first, rest @ ..] => {
                                if !rest.is_empty() {
                                    self.problem(
                                        &path,
                                        Refusal::new(
                                            "IMPORT_CELL_FILES_EXTRA",
                                            format!("Column '{name}': only the first of {} files was kept", rest.len() + 1),
                                        )
                                        .with("column", name.as_str())
                                        .with("count", rest.len() + 1),
                                    );
                                }
                                self.upload(*first)
                                    .await?
                                    .map(|(id, _, _)| json!(id.to_string()))
                            }
                        }
                    }
                } else {
                    match import_table::convert(ty, &raw) {
                        Ok(v) => v,
                        Err(r) => {
                            let message =
                                format!("Column '{name}': {}; cell left empty", r.message);
                            self.problem(
                                &path,
                                Refusal { message, ..r }.with("column", name.as_str()),
                            );
                            None
                        }
                    }
                };
                let Some(value) = value else { continue };
                // Checked one cell at a time: one bad cell must not cost
                // the whole row.
                match prop.property_type.validate_value(&value) {
                    Ok(_)
                        if prop.property_type == PropertyType::Select
                            && !prop.options.is_empty()
                            && !prop.options.iter().any(|o| {
                                value.as_str().is_some_and(|s| o.canonical_name_equals(s))
                            }) =>
                    {
                        self.problem(
                            &path,
                            Refusal::new(
                                "IMPORT_CELL_NOT_AN_OPTION",
                                format!("Column '{name}': '{}' is not one of its options; cell left empty", raw.trim()),
                            )
                            .with("column", name.as_str())
                            .with("value", raw.trim()),
                        );
                    }
                    Ok(v) => {
                        values.insert(prop.name.clone(), v);
                    }
                    Err(msg) => self.problem(
                        &path,
                        Refusal::new(
                            "IMPORT_CELL_INVALID",
                            format!("Column '{name}': {msg}; cell left empty"),
                        )
                        .with("column", name.as_str()),
                    ),
                }
            }
        }
        let entry =
            collection_service::create_entry(self.pool, db_id, Some(title), values, self.graph)
                .await?;
        self.counts.entries += 1;
        Ok(entry.id)
    }

    async fn write_body(&mut self, i: usize) -> Result<(), AppError> {
        let plan = self.plan;
        let doc = &plan.docs[i];
        let Some(id) = self.ids[i] else { return Ok(()) };
        if doc.kind == Kind::Database {
            return Ok(());
        }
        let body = match doc.md.and_then(|md| plan.texts.get(&md).map(|t| (md, t))) {
            Some((md, text)) => {
                let (_, rest) = import_markdown::split_title(text);
                let rest = if doc.kind == Kind::Entry {
                    let headers: Vec<String> = doc
                        .parent
                        .and_then(|p| plan.docs[p].table)
                        .map(|t| {
                            plan.tables[t]
                                .table
                                .headers
                                .iter()
                                .map(|h| h.to_lowercase())
                                .collect()
                        })
                        .unwrap_or_default();
                    import_markdown::split_property_lines(rest, |k| {
                        headers.contains(&k.to_lowercase())
                    })
                    .1
                } else {
                    rest
                };
                Some((
                    parent_dir(&plan.file_paths[md]).to_string(),
                    rest.to_string(),
                ))
            }
            None => None,
        };
        if body.is_none() && doc.loose_files.is_empty() {
            return Ok(());
        }
        let mut nodes = Vec::new();
        if let Some((base, text)) = &body {
            let mut targets: HashMap<String, Target> = HashMap::new();
            let mut unresolved = 0;
            for href in import_markdown::hrefs(text) {
                let target = match classify_href(base, &href) {
                    Href::External(u) => Some(Target::External(u)),
                    Href::Nothing => None,
                    Href::Path(p) => match plan.by_path.get(&p).copied() {
                        Some(Resolved::Doc(d)) => self.ids[d].map(|id| {
                            if plan.docs[d].kind == Kind::Database {
                                Target::Database(id)
                            } else {
                                Target::Page(id)
                            }
                        }),
                        Some(Resolved::File(f)) => self
                            .upload(f)
                            .await?
                            .map(|(id, name, image)| Target::File { id, name, image }),
                        None => {
                            unresolved += 1;
                            None
                        }
                    },
                };
                if let Some(t) = target {
                    targets.insert(href, t);
                }
            }
            if unresolved > 0 {
                let path = doc.path.clone();
                self.problem(
                    path,
                    Refusal::new(
                        "IMPORT_LINKS_OUTSIDE",
                        format!("{unresolved} link(s) point outside the archive: kept as text"),
                    )
                    .with("count", unresolved),
                );
            }
            struct Resolver(HashMap<String, Target>);
            impl Links for Resolver {
                fn resolve(&self, href: &str) -> Option<Target> {
                    self.0.get(href).cloned()
                }
            }
            nodes = import_markdown::to_nodes(text, &Resolver(targets));
        }
        for f in doc.loose_files.clone() {
            if let Some((fid, name, image)) = self.upload(f).await? {
                let url = format!("/api/files/{fid}");
                nodes.push(if image {
                    json!({ "type": "img", "url": url, "children": [{ "text": "" }] })
                } else {
                    json!({ "type": "file", "url": url, "name": name, "children": [{ "text": "" }] })
                });
            }
        }
        if nodes.is_empty() {
            return Ok(());
        }
        match block_service::update_block_properties(
            self.pool,
            id,
            json!({ "content": nodes }),
            self.user_id,
        )
        .await
        {
            Ok(_) => Ok(()),
            Err(e) => {
                let r = e.as_refusal().ok_or(e)?;
                let path = doc.path.clone();
                self.problem(
                    path,
                    because("IMPORT_BODY_NOT_IMPORTED", "Page body not imported", &r),
                );
                Ok(())
            }
        }
    }
}

/// Create everything the plan holds, as `user_id`.
pub async fn run(
    pool: &PgPool,
    graph: &PermissionGraph,
    user_id: Uuid,
    source: Source,
    plan: &Plan,
) -> Result<ImportReport, AppError> {
    let keys: Vec<String> = plan.docs.iter().map(|d| d.key.clone()).collect();
    let known = known(pool, graph, user_id, keys).await?;
    let mut runner = Runner {
        pool,
        graph,
        user_id,
        source: Arc::new(Mutex::new(source)),
        plan,
        ids: vec![None; plan.docs.len()],
        created: vec![false; plan.docs.len()],
        uploads: HashMap::new(),
        schemas: HashMap::new(),
        left_out: HashSet::new(),
        uploads_stopped: false,
        counts: Counts::default(),
        already: 0,
        problems: plan.problems.clone(),
        more_problems: 0,
    };
    runner.problems.truncate(MAX_PROBLEMS);
    runner.run(&known).await?;
    let roots = plan.roots.iter().filter_map(|&r| runner.ids[r]).collect();
    tracing::info!(
        target: "audit",
        event = "data_import",
        %user_id,
        format = plan.format,
        pages = runner.counts.pages,
        databases = runner.counts.databases,
        entries = runner.counts.entries,
        files = runner.counts.files,
        already_imported = runner.already,
        problems = runner.problems.len() + runner.more_problems,
        "data imported"
    );
    Ok(ImportReport {
        created: runner.counts,
        already_imported: runner.already,
        problems: runner.problems,
        more_problems: runner.more_problems,
        roots,
    })
}

/// Open a staged upload and lay out its plan, off the async runtime.
pub async fn open(
    staged: &TempFile,
    file_name: String,
    tmp_dir: &Path,
    options: ImportOptions,
) -> Result<(Source, Plan), AppError> {
    let staged = staged.path.clone();
    let tmp_dir = tmp_dir.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let mut source = Source::open(&staged, &file_name, &tmp_dir)?;
        let plan = build_plan(&mut source, &options)?;
        Ok((source, plan))
    })
    .await
    .map_err(|e| AppError::internal("import: reader task", e))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notion_names_lose_their_id_and_key_on_it() {
        assert_eq!(
            title_of("Groceries 0123456789abcdef0123456789abcdef"),
            "Groceries"
        );
        assert_eq!(title_of("Plain name"), "Plain name");
        assert_eq!(
            key_for(
                "x/Groceries 0123456789ABCDEF0123456789abcdef.md",
                "Groceries 0123456789ABCDEF0123456789abcdef"
            ),
            "notion:0123456789abcdef0123456789abcdef"
        );
    }

    #[test]
    fn links_resolve_relative_to_their_page_and_never_climb_out() {
        match classify_href("Home", "Sub%20Page.md") {
            Href::Path(p) => assert_eq!(p, "Home/Sub Page.md"),
            _ => panic!(),
        }
        match classify_href("Home/Sub", "../img.png#x") {
            Href::Path(p) => assert_eq!(p, "Home/img.png"),
            _ => panic!(),
        }
        assert!(matches!(
            classify_href("", "../../etc/passwd"),
            Href::Nothing
        ));
        assert!(matches!(
            classify_href("", "javascript:alert(1)"),
            Href::Nothing
        ));
        assert!(matches!(
            classify_href("", "https://example.com"),
            Href::External(_)
        ));
    }

    fn plan_of(entries: &[(&str, &[u8])]) -> Plan {
        use std::io::Write;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            for (name, bytes) in entries {
                w.start_file(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                w.write_all(bytes).unwrap();
            }
            w.finish().unwrap();
        }
        let dir = std::env::temp_dir();
        let staged = TempFile::new(&dir, ".zip");
        std::fs::write(&staged.path, buf.into_inner()).unwrap();
        let mut source = Source::open(&staged.path, "x.zip", &dir).unwrap();
        build_plan(&mut source, &ImportOptions::default()).unwrap()
    }

    fn titled(plan: &Plan, title: &str) -> usize {
        plan.docs
            .iter()
            .position(|d| d.title == title)
            .unwrap_or_else(|| panic!("no {title}"))
    }

    #[test]
    fn a_page_never_takes_the_folder_of_a_database_sharing_its_title() {
        let (p, d, r) = (
            "11111111111111111111111111111111",
            "22222222222222222222222222222222",
            "33333333333333333333333333333333",
        );
        let page = format!("Tasks {p}.md");
        let csv = format!("Tasks {d}.csv");
        let row = format!("Tasks {d}/Milk {r}.md");
        let plan = plan_of(&[
            (&page, b"# Tasks\n\nNotes about tasks.\n"),
            (&csv, b"Name\nMilk\n"),
            (&row, b"# Milk\n\nFrom the shop.\n"),
        ]);
        let milk = &plan.docs[titled(&plan, "Milk")];
        assert_eq!(milk.kind, Kind::Entry, "the row body stays with its row");
        assert!(milk.md.is_some());
        let page = plan.docs.iter().find(|d| d.kind == Kind::Page).unwrap();
        assert!(page.children.is_empty());
    }

    #[test]
    fn two_items_carrying_one_id_keep_distinct_keys() {
        let id = "44444444444444444444444444444444";
        let (a, b) = (format!("A {id}.md"), format!("B {id}.md"));
        let plan = plan_of(&[(&a, b"# A\n"), (&b, b"# B\n")]);
        let keys: HashSet<&str> = plan.docs.iter().map(|d| d.key.as_str()).collect();
        assert_eq!(keys.len(), 2);
        assert!(
            plan.problems
                .iter()
                .any(|p| p.code == "IMPORT_SHARED_IDENTIFIER")
        );
    }

    #[test]
    fn column_names_avoid_the_title_column_and_each_other() {
        let headers: Vec<String> = ["Name", "Title", "Tag", "tag", ""]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let named = column_names(&headers, &[1, 2, 3, 4]);
        let names: Vec<&str> = named.iter().map(|(_, n, _)| n.as_str()).collect();
        assert_eq!(names, vec!["Title (2)", "Tag", "tag (2)", "Column 5"]);
    }
}
