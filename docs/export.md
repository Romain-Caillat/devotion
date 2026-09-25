# Exporting your data

**Export my data**, at the bottom of the sidebar, downloads one zip
holding everything you own in Devotion, in formats other tools open
without Devotion.

## Export is not backup

| | Export | Backup ([backup.md](backup.md)) |
| --- | --- | --- |
| Purpose | Leave with your data, open it elsewhere | Rebuild this installation after a failure |
| Who | Any signed-in user, for what they own | The server, for the whole installation |
| Format | Markdown, CSV, original files | One encrypted `age` archive |
| Encrypted | **No** | Yes, with the backup passphrase |
| Restorable into Devotion | No | Yes |

## What is in the zip

```text
devotion-export-20260925-101500/
  README.txt              what the archive is, what it is not
  Home.md                 a page, as Markdown
  Home/Notes.md           its sub-pages, in a folder of the same name
  Home/Budget.csv         a database: one row per entry, title first
  Home/Budget/Rent.md     an entry with a written body
  files/photo.png         every upload the exported content uses, unchanged
  devotion-blocks.json    the raw records, for lossless tooling
```

- **Pages** are CommonMark / GitHub-flavoured Markdown. Images and
  attachments point at `files/`, links to other exported pages and
  databases are relative links, so the folder reads as-is in any
  Markdown viewer (Obsidian, VS Code, GitHub).
- **Databases** are RFC 4180 CSV in UTF-8 with a byte-order mark, so a
  spreadsheet opens accents correctly. Multi-select values are joined
  with `, `; a relation shows the linked entry's title; a file column
  shows the path of the file inside the archive.
- **Dashboards** have no standard format: they are only in
  `devotion-blocks.json`.

## What is left out

- Pages, databases and dashboards someone else owns, even when they are
  shared with you. Ask their owner for an export.
- The trash.
- Uploads that no exported content references.
- Sharing settings, views, comments and history.

## Warnings

⚠️ **The zip is not encrypted.** Anyone who gets the file can read
all of it. Content marked as protected in Devotion is written in clear
text too; the in-zip README counts how many such items were exported.

Each export is recorded in the server log (`target=audit`,
`event=data_export`) with the user and what was exported.

A guest opening a share link cannot export.
