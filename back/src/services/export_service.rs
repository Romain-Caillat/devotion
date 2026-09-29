//! platform/export-data — leave with your data, in formats other tools
//! read without conversion.
//!
//! One zip per export:
//!
//! ```text
//! devotion-export-20260925-101500/
//!   README.txt              what this is, what it is not (a backup)
//!   <Page>.md               a page, as Markdown
//!   <Page>/…                its sub-pages and nested databases
//!   <Database>.csv          a database, one row per entry
//!   <Database>/<Entry>.md   an entry that has a written body
//!   files/…                 every upload the exported content uses
//!   devotion-blocks.json    the raw records, for lossless re-import
//! ```
//!
//! Scope: only blocks the caller **owns** (directly or inherited). A page
//! shared with the caller as viewer or editor is someone else's data and
//! stays out. Uploads are included only when exported content references
//! them — the `files` table has no owner, so dumping it would hand over
//! other people's uploads.
//!
//! Formula and rollup columns are computed for the exporting user, the
//! way they read them in the app (after links to entries they cannot
//! read are stripped), and written to the CSV only: the raw records
//! keep stored values only, like the database.
//!
//! An export is not a backup: it cannot be restored (see
//! `docs/backup.md`). And unlike a backup it is written in clear text.

use std::collections::{HashMap, HashSet};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use devotion_shared::models::block::{BlockType, DEFAULT_ENCRYPTION_TIER};
use devotion_shared::models::property::{Decorator, Property, PropertyType};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::blocks::{self, BlockRow};
use crate::db::files;
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};
use crate::services::compute_service::{self, Viewer};
use crate::services::export_markdown::{self, LinkResolver};
use crate::services::permission_service::Relation;
use crate::services::protected_value;
use crate::services::wording::{self, Language, Untitled};
use crate::services::{file_service, visibility_service};

/// Folder holding the uploads inside the archive root.
const FILES_DIR: &str = "files";
const README: &str = "README.txt";
const RAW_JSON: &str = "devotion-blocks.json";
/// Longest file or folder name derived from a title, in characters.
const MAX_NAME_CHARS: usize = 80;

/// What went into an export — logged to the audit trail and shown in
/// the archive's README.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportSummary {
    pub pages: usize,
    pub databases: usize,
    pub entries: usize,
    pub dashboards: usize,
    pub files: usize,
    /// Uploads referenced by the content but missing from disk or from
    /// the files table.
    pub missing_files: usize,
    /// Items marked as protected (an encryption tier above "at rest",
    /// or a database column labelled as encrypted) now in clear text.
    pub protected: usize,
}

/// A finished export: an open, already-unlinked temp file (so it
/// disappears when dropped, even if the download is abandoned).
pub struct ExportArchive {
    pub file: std::fs::File,
    pub size_bytes: u64,
    pub file_name: String,
    pub summary: ExportSummary,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Page,
    /// A page whose parent database is exported too: a CSV row.
    Entry,
    Database,
    Dashboard,
    /// A saved cross-database query: no file of its own (its definition
    /// travels in the raw JSON dump), and never a page or an entry.
    View,
}

struct Node {
    row: BlockRow,
    kind: Kind,
    children: Vec<usize>,
    /// Folder the node's own file lives in (archive-root relative).
    dir: Vec<String>,
    /// File or folder name, without extension; unique in `dir`.
    stem: String,
    /// The node's own file, when it has one.
    file: Option<Vec<String>>,
}

enum Content {
    Bytes(Vec<u8>),
    Disk(PathBuf),
}

/// Build the export of everything `user_id` owns. `viewer` is the same
/// user: computed columns are evaluated for them.
///
/// `storage_root` is where uploads live (`file_service::storage_root()`
/// in production); `tmp_dir` receives the archive while it is written.
pub async fn export_owned(
    pool: &PgPool,
    viewer: &Viewer,
    user_id: Uuid,
    storage_root: &Path,
    tmp_dir: &Path,
) -> Result<ExportArchive, AppError> {
    let now = chrono::Utc::now();
    let mut owned = Vec::new();
    for row in blocks::list_page_tree(pool).await? {
        if viewer
            .graph
            .can_access(user_id, row.id, Relation::Owner)
            .await
        {
            owned.push(row);
        }
    }

    let language = wording::account_language(pool, user_id).await;
    let mut tree = Tree::build(owned, language);
    tree.computed = computed_cells(pool, viewer, &tree).await?;
    let page_ids: Vec<Uuid> = tree
        .nodes
        .iter()
        .filter(|n| matches!(n.kind, Kind::Page | Kind::Entry))
        .map(|n| n.row.id)
        .collect();
    tree.linked = crate::services::linked_view_service::sources_of_hosted(pool, &page_ids).await?;

    // Uploads referenced by exported content.
    let mut file_ids = Vec::new();
    for node in &tree.nodes {
        if let Some(content) = node.row.properties.get("content") {
            export_markdown::referenced_files(content, &mut file_ids);
        }
        if node.kind == Kind::Entry {
            for id in tree.entry_file_values(node) {
                if !file_ids.contains(&id) {
                    file_ids.push(id);
                }
            }
        }
    }
    let mut file_paths: HashMap<Uuid, Vec<String>> = HashMap::new();
    let mut uploads: Vec<(Vec<String>, PathBuf)> = Vec::new();
    let mut taken_files = HashSet::new();
    let mut missing_files = 0;
    let mut upload_bytes: u64 = 0;
    for id in file_ids {
        let row = match files::get_file(pool, id).await {
            Ok(row) => row,
            Err(AppError::NotFound(_)) => {
                missing_files += 1;
                continue;
            }
            Err(e) => return Err(e),
        };
        let name = unique_name(&mut taken_files, &sanitize(&row.filename, "file"), true);
        let path = vec![FILES_DIR.to_string(), name];
        file_paths.insert(id, path.clone());
        upload_bytes += row.size_bytes.max(0) as u64;
        uploads.push((path, storage_root.join(&row.storage_path)));
    }
    tree.files = file_paths;

    let mut summary = tree.summary();
    summary.files = uploads.len();
    summary.missing_files = missing_files;

    let root = format!("devotion-export-{}", now.format("%Y%m%d-%H%M%S"));
    let mut entries: Vec<(Vec<String>, Content)> = Vec::new();
    for (i, node) in tree.nodes.iter().enumerate() {
        match (node.kind, &node.file) {
            (Kind::Page | Kind::Entry, Some(path)) => {
                entries.push((
                    path.clone(),
                    Content::Bytes(tree.page_markdown(i).into_bytes()),
                ));
            }
            (Kind::Database, Some(path)) => {
                entries.push((
                    path.clone(),
                    Content::Bytes(tree.database_csv(i).into_bytes()),
                ));
            }
            _ => {}
        }
    }
    let raw: Vec<&BlockRow> = tree.nodes.iter().map(|n| &n.row).collect();
    let raw =
        serde_json::to_vec_pretty(&raw).map_err(|e| AppError::internal("export: raw JSON", e))?;
    entries.push((vec![RAW_JSON.to_string()], Content::Bytes(raw)));
    for (path, disk) in uploads {
        entries.push((path, Content::Disk(disk)));
    }

    // The archive is staged on disk, usually PostgreSQL's disk: refuse
    // up front rather than fill it (same margin as uploads). The
    // estimate ignores compression, so it only errs on the safe side.
    let estimate: u64 = upload_bytes
        + entries
            .iter()
            .map(|(_, c)| match c {
                Content::Bytes(b) => b.len() as u64,
                Content::Disk(_) => 0,
            })
            .sum::<u64>();
    let available = fs4::available_space(tmp_dir)
        .map_err(|e| AppError::internal("export: reading free disk space", e))?;
    if !file_service::leaves_enough_room(available, estimate) {
        tracing::error!(available, estimate, "export refused: disk almost full");
        return Err(AppError::refused(
            file_service::DISK_FULL,
            "The server is running out of disk space; the export was not created",
        ));
    }

    let tmp_path = tmp_dir.join(format!("devotion-export-{}.zip.part", Uuid::new_v4()));
    let written = {
        let tmp_path = tmp_path.clone();
        tokio::task::spawn_blocking(move || write_zip(&tmp_path, &root, entries, summary, now))
            .await
    };
    // Any failure (including a panicked writer) leaves no partial file.
    let (file, size_bytes, summary) = written
        .map_err(|e| AppError::internal("export: writer task", e))
        .and_then(|r| r)
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp_path);
        })?;

    audit_service::record(
        pool,
        AuditEvent::DataExported,
        Actor::user(user_id),
        None,
        serde_json::json!({
            "pages": summary.pages,
            "databases": summary.databases,
            "entries": summary.entries,
            "dashboards": summary.dashboards,
            "files": summary.files,
            "missingFiles": summary.missing_files,
            "protected": summary.protected,
            "sizeBytes": size_bytes,
        }),
    )
    .await;

    Ok(ExportArchive {
        file,
        size_bytes,
        file_name: format!("devotion-export-{}.zip", now.format("%Y%m%d-%H%M%S")),
        summary,
    })
}

/// Blocking half: write the archive, then hand back the open file with
/// its path already removed.
fn write_zip(
    tmp_path: &Path,
    root: &str,
    entries: Vec<(Vec<String>, Content)>,
    mut summary: ExportSummary,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<(std::fs::File, u64, ExportSummary), AppError> {
    use chrono::{Datelike, Timelike};
    use zip::write::SimpleFileOptions;

    let err = |e: &dyn std::fmt::Display| {
        AppError::internal("export: writing the archive", e.to_string())
    };
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(tmp_path)
        .map_err(|e| err(&e))?;
    let mut zip = zip::ZipWriter::new(file);
    let stamp = zip::DateTime::from_date_and_time(
        now.year().clamp(1980, 2107) as u16,
        now.month() as u8,
        now.day() as u8,
        now.hour() as u8,
        now.minute() as u8,
        now.second() as u8,
    )
    .unwrap_or_default();
    let text = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(stamp)
        .large_file(true);
    // Uploads are mostly already compressed (images, PDFs, video).
    let stored = text.compression_method(zip::CompressionMethod::Stored);

    for (path, content) in entries {
        let name = format!("{root}/{}", path.join("/"));
        match content {
            Content::Bytes(bytes) => {
                zip.start_file(name, text).map_err(|e| err(&e))?;
                zip.write_all(&bytes).map_err(|e| err(&e))?;
            }
            Content::Disk(disk) => match std::fs::File::open(&disk) {
                Ok(mut src) => {
                    zip.start_file(name, stored).map_err(|e| err(&e))?;
                    std::io::copy(&mut src, &mut zip).map_err(|e| err(&e))?;
                }
                Err(e) => {
                    tracing::warn!("export: upload missing on disk ({}): {e}", disk.display());
                    summary.files -= 1;
                    summary.missing_files += 1;
                    continue;
                }
            },
        }
    }
    zip.start_file(format!("{root}/{README}"), text)
        .map_err(|e| err(&e))?;
    zip.write_all(readme(&summary, now).as_bytes())
        .map_err(|e| err(&e))?;

    let mut file = zip.finish().map_err(|e| err(&e))?;
    file.flush().map_err(|e| err(&e))?;
    let size = file.seek(SeekFrom::End(0)).map_err(|e| err(&e))?;
    file.seek(SeekFrom::Start(0)).map_err(|e| err(&e))?;
    // Unlink now: the open handle keeps the bytes readable, and the
    // space is reclaimed as soon as the response is done or dropped.
    let _ = std::fs::remove_file(tmp_path);
    Ok((file, size, summary))
}

fn readme(s: &ExportSummary, now: chrono::DateTime<chrono::Utc>) -> String {
    let mut out = format!(
        "Devotion export — {}\n\
         \n\
         This archive holds everything you own in Devotion, in open formats:\n\
         - pages as Markdown (.md), with their sub-pages in a folder of the same name;\n\
         - databases as CSV (.csv, UTF-8), one row per entry; an entry with a written\n\
           body also gets a Markdown file in the database's folder;\n\
         - uploaded files as they were uploaded, in files/;\n\
         - {RAW_JSON}: the raw records (including dashboards and every\n\
           property), for tools that want the full detail.\n\
         \n\
         Contents: {} pages, {} databases ({} entries), {} dashboards, {} files.\n",
        now.format("%Y-%m-%d %H:%M UTC"),
        s.pages,
        s.databases,
        s.entries,
        s.dashboards,
        s.files,
    );
    if s.missing_files > 0 {
        out.push_str(&format!(
            "{} referenced file(s) could not be found on the server and are missing.\n",
            s.missing_files
        ));
    }
    out.push_str(
        "\n\
         THIS IS NOT A BACKUP. An export cannot be restored into Devotion: views,\n\
         dashboards layouts, sharing and history are not rebuilt from it. Backups\n\
         are the encrypted archives described in docs/backup.md.\n\
         \n\
         THIS ARCHIVE IS NOT ENCRYPTED. Anyone who gets this file can read all of it.\n",
    );
    if s.protected > 0 {
        out.push_str(&format!(
            "It includes {} item(s) marked as protected in Devotion, now in clear text.\n",
            s.protected
        ));
    }
    out
}

struct Tree {
    nodes: Vec<Node>,
    index: HashMap<Uuid, usize>,
    files: HashMap<Uuid, Vec<String>>,
    /// Formula and rollup values per entry, keyed by column name.
    computed: HashMap<Uuid, serde_json::Map<String, Value>>,
    /// databases/embed-linked-views — linked view id → its source, for
    /// the linked views hosted by exported pages. A linked view renders
    /// as a link to its source, when the source is exported too.
    linked: HashMap<Uuid, Uuid>,
    /// The exporting account's language: what nobody titled is named in it.
    language: Language,
}

/// Formula and rollup values of every exported entry, for `viewer`.
/// Computed on copies: the rows themselves (and so the raw JSON) keep
/// stored values only. Links the viewer cannot read are stripped first,
/// so a formula reading a Relation cell cannot reveal one.
async fn computed_cells(
    pool: &PgPool,
    viewer: &Viewer,
    tree: &Tree,
) -> Result<HashMap<Uuid, serde_json::Map<String, Value>>, AppError> {
    let mut out = HashMap::new();
    for db in tree.nodes.iter().filter(|n| n.kind == Kind::Database) {
        let schema = schema_of(&db.row);
        let computed: Vec<&str> = schema
            .iter()
            .filter(|p| p.property_type.is_computed())
            .map(|p| p.name.as_str())
            .collect();
        if computed.is_empty() {
            continue;
        }
        let rows: Vec<BlockRow> = db
            .children
            .iter()
            .map(|&c| &tree.nodes[c])
            .filter(|n| n.kind == Kind::Entry)
            .map(|n| n.row.clone())
            .collect();
        if rows.is_empty() {
            continue;
        }
        let mut rows = visibility_service::hide_unreadable_relations(
            pool,
            &viewer.graph,
            &viewer.caller,
            rows,
        )
        .await?;
        compute_service::compute_entries(pool, viewer, &schema, &mut rows).await?;
        for row in rows {
            let cells: serde_json::Map<String, Value> = computed
                .iter()
                .filter_map(|name| entry_value(&row, name).map(|v| (name.to_string(), v.clone())))
                .collect();
            out.insert(row.id, cells);
        }
    }
    Ok(out)
}

impl Tree {
    fn build(rows: Vec<BlockRow>, language: Language) -> Self {
        let index: HashMap<Uuid, usize> = rows.iter().enumerate().map(|(i, r)| (r.id, i)).collect();
        let kinds: Vec<Kind> = rows
            .iter()
            .map(|r| match r.block_type {
                BlockType::Collection => Kind::Database,
                BlockType::Dashboard => Kind::Dashboard,
                BlockType::GlobalView => Kind::View,
                _ => {
                    let parent_is_db = r
                        .parent_id
                        .and_then(|p| index.get(&p))
                        .is_some_and(|&p| rows[p].block_type == BlockType::Collection);
                    if parent_is_db {
                        Kind::Entry
                    } else {
                        Kind::Page
                    }
                }
            })
            .collect();
        let mut nodes: Vec<Node> = rows
            .into_iter()
            .zip(kinds)
            .map(|(row, kind)| Node {
                row,
                kind,
                children: Vec::new(),
                dir: Vec::new(),
                stem: String::new(),
                file: None,
            })
            .collect();
        let mut roots = Vec::new();
        for i in 0..nodes.len() {
            match nodes[i].row.parent_id.and_then(|p| index.get(&p).copied()) {
                Some(p) if p != i => nodes[p].children.push(i),
                _ => roots.push(i),
            }
        }

        let mut tree = Tree {
            nodes,
            index,
            files: HashMap::new(),
            computed: HashMap::new(),
            linked: HashMap::new(),
            language,
        };
        let mut visited = vec![false; tree.nodes.len()];
        let mut root_names: HashSet<String> =
            [FILES_DIR, "readme", RAW_JSON.trim_end_matches(".json")]
                .iter()
                .map(|s| s.to_string())
                .collect();
        tree.place(&roots, Vec::new(), &mut root_names, &mut visited);
        // A parent cycle (a bug elsewhere) would leave nodes unreached:
        // export them at the root rather than drop them.
        let stray: Vec<usize> = (0..tree.nodes.len()).filter(|&i| !visited[i]).collect();
        if !stray.is_empty() {
            tracing::warn!(
                "export: {} blocks unreachable from a root (parent cycle?)",
                stray.len()
            );
            tree.place(&stray, Vec::new(), &mut root_names, &mut visited);
        }
        tree
    }

    /// Give each node a unique name in its folder, then its children,
    /// breadth first (no recursion: depth is unbounded in the data).
    fn place(
        &mut self,
        first: &[usize],
        dir: Vec<String>,
        taken: &mut HashSet<String>,
        visited: &mut [bool],
    ) {
        let mut queue: std::collections::VecDeque<(Vec<usize>, Vec<String>, HashSet<String>)> =
            std::collections::VecDeque::new();
        self.place_level(first, &dir, taken, visited, &mut queue);
        while let Some((level, dir, mut names)) = queue.pop_front() {
            self.place_level(&level, &dir, &mut names, visited, &mut queue);
        }
    }

    fn place_level(
        &mut self,
        level: &[usize],
        dir: &[String],
        taken: &mut HashSet<String>,
        visited: &mut [bool],
        queue: &mut std::collections::VecDeque<(Vec<usize>, Vec<String>, HashSet<String>)>,
    ) {
        for &i in level {
            if visited[i] {
                continue;
            }
            visited[i] = true;
            let node = &self.nodes[i];
            let fallback = self.untitled(node.kind);
            let title = title_of(&node.row, fallback);
            let stem = unique_name(taken, &sanitize(&title, fallback), false);
            let has_children = !node.children.is_empty();
            let file = match node.kind {
                Kind::Page => Some(format!("{stem}.md")),
                Kind::Entry => {
                    let body = node
                        .row
                        .properties
                        .get("content")
                        .is_some_and(export_markdown::has_content);
                    (body || has_children).then(|| format!("{stem}.md"))
                }
                Kind::Database => Some(format!("{stem}.csv")),
                Kind::Dashboard | Kind::View => None,
            };
            let node = &mut self.nodes[i];
            node.dir = dir.to_vec();
            node.file = file.map(|f| {
                let mut p = dir.to_vec();
                p.push(f);
                p
            });
            node.stem = stem.clone();
            if has_children {
                let mut child_dir = dir.to_vec();
                child_dir.push(stem);
                queue.push_back((node.children.clone(), child_dir, HashSet::new()));
            }
        }
    }

    fn summary(&self) -> ExportSummary {
        let mut s = ExportSummary::default();
        for node in &self.nodes {
            match node.kind {
                Kind::Page => s.pages += 1,
                Kind::Entry => s.entries += 1,
                Kind::Database => {
                    s.databases += 1;
                    s.protected += schema_of(&node.row)
                        .iter()
                        .filter(|p| {
                            p.decorators.iter().any(|d| {
                                matches!(
                                    d,
                                    Decorator::ZeroKnowledge
                                        | Decorator::EncryptedServer
                                        | Decorator::EncryptedRest
                                )
                            })
                        })
                        .count();
                }
                Kind::Dashboard => s.dashboards += 1,
                Kind::View => {}
            }
            if node.row.encryption_tier < DEFAULT_ENCRYPTION_TIER {
                s.protected += 1;
            }
        }
        s
    }

    fn entry_file_values(&self, entry: &Node) -> Vec<Uuid> {
        let Some(&db) = entry.row.parent_id.as_ref().and_then(|p| self.index.get(p)) else {
            return Vec::new();
        };
        schema_of(&self.nodes[db].row)
            .iter()
            .filter(|p| p.property_type == PropertyType::File)
            .filter_map(|p| entry_value(&entry.row, &p.name))
            .filter_map(|v| v.as_str().and_then(|s| Uuid::parse_str(s).ok()))
            .collect()
    }

    /// What an untitled node of this kind is called, in the exporting
    /// account's language.
    fn untitled(&self, kind: Kind) -> &'static str {
        let kind = match kind {
            Kind::Database => Untitled::Database,
            Kind::Dashboard => Untitled::Dashboard,
            Kind::View => Untitled::View,
            Kind::Page | Kind::Entry => Untitled::Page,
        };
        wording::untitled(self.language, kind)
    }

    /// Where a link to `id` should point: the node's own file, or for an
    /// entry without one, its database's CSV.
    fn target_path(&self, id: Uuid) -> Option<(String, &Vec<String>)> {
        let id = self.linked.get(&id).copied().unwrap_or(id);
        let node = &self.nodes[*self.index.get(&id)?];
        if let Some(path) = &node.file {
            return Some((title_of(&node.row, self.untitled(node.kind)), path));
        }
        if node.kind == Kind::Entry {
            let db = &self.nodes[*self.index.get(&node.row.parent_id?)?];
            return db
                .file
                .as_ref()
                .map(|p| (title_of(&node.row, self.untitled(node.kind)), p));
        }
        None
    }

    fn page_markdown(&self, i: usize) -> String {
        let node = &self.nodes[i];
        let links = Links {
            tree: self,
            from_dir: &node.dir,
        };
        let title = title_of(&node.row, self.untitled(node.kind));
        let mut out = format!(
            "# {}\n",
            export_markdown::escape_inline(&title.replace(['\n', '\r'], " "))
        );
        let body = node
            .row
            .properties
            .get("content")
            .map(|c| export_markdown::to_markdown(c, &links))
            .unwrap_or_default();
        if !body.is_empty() {
            out.push('\n');
            out.push_str(&body);
        }
        // Sub-pages and nested databases, so the Markdown alone shows
        // what hangs under this page.
        let subs: Vec<String> = node
            .children
            .iter()
            .filter(|&&c| self.nodes[c].kind != Kind::Entry)
            .filter_map(|&c| links.block(self.nodes[c].row.id))
            .map(|(t, p)| format!("- [{}]({p})", t.replace(['[', ']'], "")))
            .collect();
        if !subs.is_empty() {
            out.push('\n');
            out.push_str(&subs.join("\n"));
            out.push('\n');
        }
        out
    }

    fn database_csv(&self, i: usize) -> String {
        let db = &self.nodes[i];
        let schema = schema_of(&db.row);
        let links = Links {
            tree: self,
            from_dir: &db.dir,
        };
        let mut header: Vec<String> = schema.iter().map(|p| p.name.clone()).collect();
        if header.is_empty() {
            header.push("Title".to_string());
        }
        // A byte-order mark so spreadsheet apps read UTF-8 (accents)
        // correctly when the file is double-clicked.
        let mut out = String::from("\u{feff}");
        out.push_str(&csv_line(&header));
        for &c in &db.children {
            let entry = &self.nodes[c];
            if entry.kind != Kind::Entry {
                continue;
            }
            let mut cells = vec![title_of(&entry.row, self.untitled(Kind::Entry))];
            for property in schema.iter().skip(1) {
                let value = if property.property_type.is_computed() {
                    self.computed
                        .get(&entry.row.id)
                        .and_then(|c| c.get(&property.name))
                } else {
                    // A protected value shows its clear preview; the
                    // ciphertext travels in `devotion-blocks.json`.
                    entry_value(&entry.row, &property.name).and_then(protected_value::cleartext)
                };
                let cell = value
                    .map(|v| self.cell(property.property_type, v, &links))
                    .unwrap_or_default();
                cells.push(cell);
            }
            out.push_str(&csv_line(&cells));
        }
        out
    }

    fn cell(&self, ty: PropertyType, value: &Value, links: &Links<'_>) -> String {
        match (ty, value) {
            (_, Value::Null) => String::new(),
            // A formula or rollup that failed to compute, as spreadsheets
            // write it.
            (PropertyType::Formula | PropertyType::Rollup, Value::Object(o))
                if o.contains_key("error") =>
            {
                "#ERROR".to_string()
            }
            (PropertyType::Formula | PropertyType::Rollup, Value::Array(items)) => items
                .iter()
                .map(|v| match v {
                    Value::String(s) => s.clone(),
                    Value::Null => String::new(),
                    other => other.to_string(),
                })
                .collect::<Vec<_>>()
                .join(", "),
            (PropertyType::MultiSelect, Value::Array(items)) => items
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", "),
            // Only name what is exported too; an id or a title of
            // something the caller does not own would leak.
            (PropertyType::Relation, Value::String(s)) => Uuid::parse_str(s)
                .ok()
                .and_then(|id| self.index.get(&id))
                .map(|&n| title_of(&self.nodes[n].row, self.untitled(self.nodes[n].kind)))
                .unwrap_or_default(),
            (PropertyType::File, Value::String(s)) => Uuid::parse_str(s)
                .ok()
                .and_then(|id| links.file(id))
                .unwrap_or_default(),
            (_, Value::String(s)) => s.clone(),
            (_, Value::Bool(b)) => b.to_string(),
            (_, Value::Number(n)) => n.to_string(),
            (_, other) => other.to_string(),
        }
    }
}

struct Links<'a> {
    tree: &'a Tree,
    from_dir: &'a [String],
}

impl Links<'_> {
    fn relative(&self, target: &[String]) -> String {
        let mut parts: Vec<String> = self.from_dir.iter().map(|_| "..".to_string()).collect();
        parts.extend(target.iter().map(|s| percent_encode(s)));
        parts.join("/")
    }
}

impl LinkResolver for Links<'_> {
    fn file(&self, id: Uuid) -> Option<String> {
        self.tree.files.get(&id).map(|p| self.relative(p))
    }

    fn block(&self, id: Uuid) -> Option<(String, String)> {
        self.tree
            .target_path(id)
            .map(|(title, path)| (title, self.relative(path)))
    }
}

fn title_of(row: &BlockRow, fallback: &str) -> String {
    row.properties
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

fn schema_of(row: &BlockRow) -> Vec<Property> {
    row.properties
        .get("schema")
        .cloned()
        .and_then(|s| serde_json::from_value(s).ok())
        .unwrap_or_default()
}

/// An entry's stored value for a column. Keys are the canonical column
/// name; a case-insensitive match covers rows written before a rename
/// changed only the case.
fn entry_value<'a>(row: &'a BlockRow, name: &str) -> Option<&'a Value> {
    let values = row.properties.get("values")?.as_object()?;
    values.get(name).or_else(|| {
        let lower = name.to_lowercase();
        values
            .iter()
            .find(|(k, _)| k.to_lowercase() == lower)
            .map(|(_, v)| v)
    })
}

/// A title made safe as a file or folder name on every OS: no path
/// separators, no reserved characters, no leading dot, bounded length.
fn sanitize(title: &str, fallback: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if c.is_control() || r#"/\:*?"<>|"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned: String = cleaned
        .trim()
        .trim_start_matches('.')
        .trim_end_matches(['.', ' '])
        .chars()
        .take(MAX_NAME_CHARS)
        .collect();
    let cleaned = cleaned.trim().to_string();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}

/// `name`, or `name (2)`, `name (3)`… — unique in `taken`, compared
/// case-insensitively (macOS and Windows file systems are). With
/// `keep_ext`, the counter goes before the extension.
fn unique_name(taken: &mut HashSet<String>, name: &str, keep_ext: bool) -> String {
    let (base, ext) = match (keep_ext, name.rfind('.')) {
        (true, Some(dot)) if dot > 0 => (&name[..dot], &name[dot..]),
        _ => (name, ""),
    };
    let mut candidate = name.to_string();
    let mut n = 2;
    while !taken.insert(candidate.to_lowercase()) {
        candidate = format!("{base} ({n}){ext}");
        n += 1;
    }
    candidate
}

fn percent_encode(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for b in segment.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// One RFC 4180 record, CRLF-terminated.
fn csv_line(cells: &[String]) -> String {
    let mut out = cells
        .iter()
        .map(|c| {
            if c.contains([',', '"', '\n', '\r']) || c.starts_with(' ') || c.ends_with(' ') {
                format!("\"{}\"", c.replace('"', "\"\""))
            } else {
                c.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    out.push_str("\r\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_and_unique() {
        let mut taken = HashSet::new();
        assert_eq!(
            unique_name(&mut taken, &sanitize("../../etc/passwd", "x"), false),
            "_.._etc_passwd"
        );
        assert_eq!(
            unique_name(&mut taken, &sanitize("  ", "Untitled"), false),
            "Untitled"
        );
        assert_eq!(
            unique_name(&mut taken, &sanitize("untitled", "Untitled"), false),
            "untitled (2)"
        );
        assert_eq!(unique_name(&mut taken, "photo.png", true), "photo.png");
        assert_eq!(unique_name(&mut taken, "Photo.PNG", true), "Photo (2).PNG");
    }

    #[test]
    fn csv_quotes_only_when_needed() {
        let line = csv_line(&[
            "plain".into(),
            "a, b".into(),
            "say \"hi\"".into(),
            "two\nlines".into(),
        ]);
        assert_eq!(line, "plain,\"a, b\",\"say \"\"hi\"\"\",\"two\nlines\"\r\n");
    }

    #[test]
    fn links_percent_encode_and_climb_out_of_the_folder() {
        let tree = Tree {
            nodes: Vec::new(),
            index: HashMap::new(),
            files: HashMap::new(),
            computed: HashMap::new(),
            linked: HashMap::new(),
            language: Language::Fr,
        };
        let dir = vec!["Home".to_string(), "Sub".to_string()];
        let links = Links {
            tree: &tree,
            from_dir: &dir,
        };
        assert_eq!(
            links.relative(&["files".into(), "my photo (1).png".into()]),
            "../../files/my%20photo%20%281%29.png"
        );
    }
}
