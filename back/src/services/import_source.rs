//! platform/import-existing-data — the uploaded file, read safely.
//!
//! An import is a zip (a Notion export, a folder of notes), or a single
//! Markdown or CSV file. Everything here is bounded, because the file
//! comes from outside: its size on disk, the number of entries, what the
//! entries claim to hold and what they really hold once inflated.
//!
//! Entry names are only ever used as lookup keys. Nothing is extracted
//! to a path derived from an entry name.
//!
//! Blocking I/O: call from `spawn_blocking`.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use uuid::Uuid;

use crate::error::AppError;
use crate::services::file_service;

/// Largest upload an import accepts. Notion splits bigger workspaces
/// into several parts, each of which can be imported in turn.
pub const MAX_IMPORT_BYTES: u64 = 512 * 1024 * 1024;
/// Entries in one archive (nested parts included).
pub const MAX_ENTRIES: usize = 20_000;
/// What all entries may inflate to, together.
pub const MAX_UNCOMPRESSED: u64 = 2 * 1024 * 1024 * 1024;
/// One page or one table.
pub const MAX_TEXT_BYTES: u64 = 10 * 1024 * 1024;
/// One attached file: the upload limit.
pub const MAX_ATTACHMENT_BYTES: u64 = 50 * 1024 * 1024;

/// A file on disk removed when dropped, whatever happens in between.
pub struct TempFile {
    pub path: PathBuf,
}

impl TempFile {
    pub fn new(dir: &Path, suffix: &str) -> Self {
        Self {
            path: dir.join(format!("devotion-import-{}{suffix}", Uuid::new_v4())),
        }
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Refuse to write `size` more bytes to `dir` when that would leave the
/// disk nearly full (same margin as uploads).
pub fn ensure_room(dir: &Path, size: u64) -> Result<(), AppError> {
    let available = fs4::available_space(dir)
        .map_err(|e| AppError::internal("import: reading free disk space", e))?;
    if !file_service::leaves_enough_room(available, size) {
        tracing::error!(available, size, "import refused: disk almost full");
        return Err(AppError::refused(
            "IMPORT_DISK_FULL",
            "The server is running out of disk space; the import was not started",
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Zip,
    Markdown,
    Csv,
}

pub struct SourceFile {
    /// `/`-separated, relative, no `.` or `..` components.
    pub path: String,
    loc: Loc,
}

#[derive(Clone, Copy)]
enum Loc {
    Zip { archive: usize, index: usize },
    Single,
}

pub struct Source {
    pub format: Format,
    pub files: Vec<SourceFile>,
    archives: Vec<zip::ZipArchive<File>>,
    single: Option<Vec<u8>>,
    /// Nested archives extracted to disk; removed with the source.
    _temps: Vec<TempFile>,
    /// Bytes inflated so far, across every read.
    inflated: u64,
}

/// polish-errors-lang — `code` names the limit that was hit; the
/// screen says it in the person's language.
fn too_big(code: &'static str, what: &str) -> AppError {
    AppError::refused(code, format!("The import is too large: {what}"))
}

fn unreadable(e: impl std::fmt::Display) -> AppError {
    AppError::refused(
        "IMPORT_ARCHIVE_UNREADABLE",
        format!("The file could not be read as an archive: {e}"),
    )
}

pub fn format_of(file_name: &str, head: &[u8]) -> Option<Format> {
    let lower = file_name.to_lowercase();
    if head.starts_with(b"PK\x03\x04") || lower.ends_with(".zip") {
        Some(Format::Zip)
    } else if lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".txt") {
        Some(Format::Markdown)
    } else if lower.ends_with(".csv") {
        Some(Format::Csv)
    } else {
        None
    }
}

/// Skipped silently: operating-system litter, never user content.
fn is_litter(path: &str) -> bool {
    path.starts_with("__MACOSX/")
        || path
            .split('/')
            .any(|c| c == ".DS_Store" || c == "Thumbs.db" || c.starts_with("._"))
}

/// A safe, normalised entry name, or `None` for anything that tries to
/// climb out or is absolute.
fn clean_name(raw: &str) -> Option<String> {
    let raw = raw.replace('\\', "/");
    if raw.starts_with('/') {
        return None;
    }
    let mut parts = Vec::new();
    for c in raw.split('/') {
        match c {
            "" | "." => {}
            ".." => return None,
            c if c.contains('\0') || c.contains(':') && c.len() == 2 => return None,
            c => parts.push(c),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

impl Source {
    /// Open the staged upload. `file_name` is the name the browser gave.
    pub fn open(staged: &Path, file_name: &str, tmp_dir: &Path) -> Result<Source, AppError> {
        let mut head = [0u8; 4];
        let n = File::open(staged)
            .and_then(|mut f| f.read(&mut head))
            .map_err(|e| AppError::internal("import: reading the upload", e))?;
        let format = format_of(file_name, &head[..n]).ok_or_else(|| {
            AppError::refused(
                "IMPORT_UNSUPPORTED_FILE",
                "Unsupported file: import a .zip export (Notion, folders of notes), a .md or a .csv file",
            )
        })?;
        match format {
            Format::Zip => Self::open_zip(staged, tmp_dir),
            Format::Markdown | Format::Csv => {
                let size = std::fs::metadata(staged).map(|m| m.len()).unwrap_or(0);
                if size > MAX_TEXT_BYTES {
                    return Err(too_big(
                        "IMPORT_TOO_LARGE_PAGE",
                        "a single page or table is limited to 10 MB",
                    ));
                }
                let bytes = std::fs::read(staged)
                    .map_err(|e| AppError::internal("import: reading the upload", e))?;
                let name = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
                let path = clean_name(name).unwrap_or_else(|| {
                    if format == Format::Csv {
                        "import.csv".into()
                    } else {
                        "import.md".into()
                    }
                });
                Ok(Source {
                    format,
                    files: vec![SourceFile {
                        path,
                        loc: Loc::Single,
                    }],
                    archives: Vec::new(),
                    single: Some(bytes),
                    _temps: Vec::new(),
                    inflated: 0,
                })
            }
        }
    }

    fn open_zip(staged: &Path, tmp_dir: &Path) -> Result<Source, AppError> {
        let outer =
            File::open(staged).map_err(|e| AppError::internal("import: reading the upload", e))?;
        let outer = zip::ZipArchive::new(outer).map_err(unreadable)?;
        let mut source = Source {
            format: Format::Zip,
            files: Vec::new(),
            archives: vec![outer],
            single: None,
            _temps: Vec::new(),
            inflated: 0,
        };
        let mut declared: u64 = 0;
        // Notion ships big exports as a zip of `…-Part-N.zip` parts:
        // those are opened too (one level deep; a zip inside a part is
        // an ordinary attachment).
        let mut nested = Vec::new();
        source.index_archive(0, &mut declared, Some(&mut nested))?;
        for index in nested {
            let temp = TempFile::new(tmp_dir, ".zip");
            let copied = {
                let archive = &mut source.archives[0];
                let mut entry = archive.by_index(index).map_err(unreadable)?;
                let size = entry.size();
                if size > MAX_IMPORT_BYTES {
                    return Err(too_big(
                        "IMPORT_TOO_LARGE_PART",
                        "a part inside the archive exceeds 512 MB",
                    ));
                }
                ensure_room(tmp_dir, size)?;
                let mut out = File::create(&temp.path)
                    .map_err(|e| AppError::internal("import: staging a part", e))?;
                let copied = std::io::copy(&mut (&mut entry).take(MAX_IMPORT_BYTES + 1), &mut out)
                    .map_err(unreadable)?;
                out.flush()
                    .map_err(|e| AppError::internal("import: staging a part", e))?;
                copied
            };
            source.count_inflated(copied)?;
            if copied > MAX_IMPORT_BYTES {
                return Err(too_big(
                    "IMPORT_TOO_LARGE_PART",
                    "a part inside the archive exceeds 512 MB",
                ));
            }
            let file = File::open(&temp.path)
                .map_err(|e| AppError::internal("import: staging a part", e))?;
            let archive = zip::ZipArchive::new(file).map_err(unreadable)?;
            source.archives.push(archive);
            source._temps.push(temp);
            let at = source.archives.len() - 1;
            source.index_archive(at, &mut declared, None)?;
        }
        Ok(source)
    }

    fn index_archive(
        &mut self,
        at: usize,
        declared: &mut u64,
        mut nested: Option<&mut Vec<usize>>,
    ) -> Result<(), AppError> {
        let archive = &mut self.archives[at];
        for index in 0..archive.len() {
            let entry = archive.by_index_raw(index).map_err(unreadable)?;
            if entry.is_dir() {
                continue;
            }
            let name = match entry.name() {
                Ok(name) => name,
                Err(error) => {
                    tracing::warn!(%error, "import: unreadable entry name skipped");
                    continue;
                }
            };
            let Some(path) = clean_name(&name) else {
                tracing::warn!(name = %name, "import: unsafe entry name skipped");
                continue;
            };
            if is_litter(&path) {
                continue;
            }
            let size = entry.size();
            if let Some(nested) = nested.as_deref_mut()
                && path.to_lowercase().ends_with(".zip")
            {
                nested.push(index);
                continue;
            }
            *declared = declared.saturating_add(size);
            if *declared > MAX_UNCOMPRESSED {
                return Err(too_big(
                    "IMPORT_TOO_LARGE_UNPACKED",
                    "its content exceeds 2 GB once unpacked",
                ));
            }
            if self.files.len() >= MAX_ENTRIES {
                return Err(too_big(
                    "IMPORT_TOO_MANY_FILES",
                    "it holds more than 20,000 files",
                ));
            }
            self.files.push(SourceFile {
                path,
                loc: Loc::Zip { archive: at, index },
            });
        }
        Ok(())
    }

    fn count_inflated(&mut self, n: u64) -> Result<(), AppError> {
        self.inflated = self.inflated.saturating_add(n);
        if self.inflated > MAX_UNCOMPRESSED {
            return Err(too_big(
                "IMPORT_TOO_LARGE_UNPACKED",
                "its content exceeds 2 GB once unpacked",
            ));
        }
        Ok(())
    }

    /// Read one file, refusing more than `limit` bytes whatever the
    /// archive claims. `Ok(None)`: over the limit.
    pub fn read(&mut self, file: usize, limit: u64) -> Result<Option<Vec<u8>>, AppError> {
        let loc = self.files[file].loc;
        let bytes = match loc {
            Loc::Single => self.single.clone().unwrap_or_default(),
            Loc::Zip { archive, index } => {
                let archive = &mut self.archives[archive];
                let entry = archive.by_index(index).map_err(unreadable)?;
                let mut buf = Vec::new();
                entry.take(limit + 1).read_to_end(&mut buf).map_err(|e| {
                    AppError::refused(
                        "IMPORT_ARCHIVE_DAMAGED",
                        format!("A file in the archive is damaged: {e}"),
                    )
                })?;
                buf
            }
        };
        self.count_inflated(bytes.len() as u64)?;
        if bytes.len() as u64 > limit {
            return Ok(None);
        }
        Ok(Some(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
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
        buf.into_inner()
    }

    #[test]
    fn entry_names_that_climb_out_are_refused() {
        assert_eq!(clean_name("a/./b.md").as_deref(), Some("a/b.md"));
        assert_eq!(clean_name("../etc/passwd"), None);
        assert_eq!(clean_name("/abs.md"), None);
        assert_eq!(clean_name("a\\..\\..\\b"), None);
    }

    #[test]
    fn nested_notion_parts_are_opened_and_litter_is_ignored() {
        let dir = std::env::temp_dir();
        let part = zip_of(&[("Home 0123456789abcdef0123456789abcdef.md", b"# Home\n")]);
        let outer = zip_of(&[
            ("Export-Part-1.zip", &part),
            ("__MACOSX/._x", b"junk"),
            ("../escape.md", b"no"),
        ]);
        let staged = TempFile::new(&dir, ".zip");
        std::fs::write(&staged.path, outer).unwrap();
        let mut source = Source::open(&staged.path, "export.zip", &dir).unwrap();
        let paths: Vec<&str> = source.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, vec!["Home 0123456789abcdef0123456789abcdef.md"]);
        assert_eq!(
            source.read(0, MAX_TEXT_BYTES).unwrap().unwrap(),
            b"# Home\n"
        );
    }

    #[test]
    fn a_read_stops_at_the_limit_whatever_the_entry_claims() {
        let dir = std::env::temp_dir();
        let staged = TempFile::new(&dir, ".zip");
        std::fs::write(&staged.path, zip_of(&[("big.bin", &vec![0u8; 4096])])).unwrap();
        let mut source = Source::open(&staged.path, "x.zip", &dir).unwrap();
        assert_eq!(source.read(0, 1024).unwrap(), None);
    }

    #[test]
    fn unsupported_files_are_refused_up_front() {
        let dir = std::env::temp_dir();
        let staged = TempFile::new(&dir, ".exe");
        std::fs::write(&staged.path, b"MZ").unwrap();
        assert!(matches!(
            Source::open(&staged.path, "tool.exe", &dir),
            Err(AppError::Refused(r)) if r.code == "IMPORT_UNSUPPORTED_FILE"
        ));
    }
}
