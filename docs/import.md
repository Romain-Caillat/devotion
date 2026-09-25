# Importing existing data

`platform/import-existing-data`. The sidebar's **Import data** entry takes:

| Source | What it becomes |
| --- | --- |
| Notion export (*Markdown & CSV*, sub-pages included), as a `.zip`, including the `…-Part-N.zip` parts Notion nests inside large exports | Pages with their hierarchy, databases with typed columns, entries with their bodies, attachments |
| A `.zip` of Markdown / CSV files (a notes folder) | Same rules; a folder with no page of its own becomes a page |
| A single `.md` / `.markdown` / `.txt` | One top-level page |
| A single `.csv` (comma or semicolon) | One top-level database |

## Flow

1. `POST /api/import/preview` with multipart `file` (and optionally `options`).
   Nothing is written. The response lists the tree, every database's columns
   with their guessed type and a few sample values, the problems already
   visible (files too large, unreadable tables), and how many items an
   earlier import of this user already brought in.
2. `POST /api/import` with the same `file` and the user's `options`:

   ```json
   { "databases": { "<key from the preview>": {
       "titleColumn": 0,
       "columns": [{ "index": 3, "type": "number" }, { "index": 4, "type": "skip" }]
   } } }
   ```

   The response reports what was created, what was already there, and every
   item that could not be imported as it was (a cell that is not a number, a
   renamed column, a refused file type, a link to a page outside the archive).

Both routes are private, for signed-in users only (a share link or a device
gets 401). Nothing is kept on the server between the two calls: the browser
sends the file again.

## Rules

- **Ownership.** Everything created belongs to the importer: top-level pages
  and databases, and sub-pages, get an owner tuple; entries inherit from their
  database. Everything goes through the ordinary services, so titles and page
  bodies are validated and recorded in page history, columns go through the
  locked schema path, and files go through the upload checks.
- **Column types.** The guess is text, number, date, checkbox, select,
  multi-select or file; the user decides. Formula, rollup and relation columns
  from Notion come in as their stored text, because computed columns are never
  stored. A cell that does not fit its column is left empty and reported, and
  its row is kept. Dates written with a slash are read day first (`25/09/2026`).
- **Links.** A paragraph that holds only a link to an imported page becomes a
  page link, one to a database becomes an embedded database view, one to a file
  becomes a file or image block. Inline links to imported pages open the page.
  Links to anything outside the archive keep their text and lose the link.
- **Attachments.** Files that pages link to are uploaded once per distinct
  content. Files in a page's folder that nothing links to are attached at the
  end of that page, so nothing is lost. SVG, HTML and executables are refused,
  exactly as for uploads.
- **Replay creates no duplicates.** `import_sources` records, per user, which
  block or file each source item became. The key is the Notion id when there
  is one, otherwise the path in the archive (or the file name for a single
  file). A CSV row with no page of its own is keyed by its title and its rank
  among rows with the same title. An attachment is keyed by its SHA-256. On
  replay:
  - an item whose block still exists and that the importer can still edit is
    **left as it is**: edits made in Devotion survive, and new children
    (sub-pages, rows) are added under it;
  - an item whose block is in the trash is skipped and reported;
  - an item whose block is gone, or that the importer can no longer edit, is
    created again.
  Another user importing the same export gets their own copy.

## Limits

| | |
| --- | --- |
| Upload | 512 MB (larger Notion exports come in parts) |
| Entries in an archive | 20,000 |
| Unpacked content | 2 GB, counted on what is really inflated, not on what the archive claims |
| One page or table | 10 MB |
| Pages and tables in total | 256 MB |
| One attachment | 50 MB (the upload limit) |
| Rows per table | 20,000 |
| Columns per database | 100 |

The upload is streamed to a temp file and refused when the disk would be left
with less than the upload margin (the same one as `file_service`). The temp
file is removed when the request ends. Archive entry names are only used as
lookup keys. Nothing is ever written to a path derived from one.
