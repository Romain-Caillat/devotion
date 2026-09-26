# Semantic index

`global-query/maintain-semantic-index` and `global-query/rebuild-index`.

The semantic index lists, for every database entry, the values of the
columns that carry a semantic tag (`is-deadline`, `is-event`,
`is-amount`, `is-location`, `is-person`, `is-status`). Cross-database
queries (the global calendar, "what is due this month") read this one
table instead of walking every collection.

## It is derived data

`blocks` stays the only source of truth. The `semantic_index` table can
be emptied and rebuilt from it at any time; losing it loses nothing.

## How it stays in step

A row trigger on `blocks` (migration `016_semantic_index.sql`) updates
the index **in the same transaction** as the write. It is a trigger, not
a service hook, because entry writes go through many paths (entry
create, cell edits, the generic PATCH, trash and restore cascades,
option renames, move, duplicate, imports, restore from backup); a
trigger is the one place none of them can skip.

The extraction rule lives in a single SQL function,
`semantic_index_entry_rows`, used by the trigger and by the rebuild, so
a rebuild produces the same rows by construction.

| Column type | Indexed as |
|---|---|
| date | `value_date` (a value that does not parse is skipped) |
| number | `value_number`, NUMERIC (never a float) |
| text, select | `value_text` |
| boolean | `value_text` `'true'` / `'false'` |
| multi-select | one row per item |

Never indexed:

- **formula / rollup** — computed per reader, never stored.
- **relation / file** — filtering on a hidden target would reveal
  relations the reader cannot see.
- columns decorated **zero-knowledge / encrypted-*** — their plaintext
  must not be copied into a second table.

The trigger never fails a user's save: every cast is guarded, and long
texts are indexed by prefix (the btree limit).

Only the writes that can change the index fire it: a page body autosave
does not. Changing a column's tags reindexes the whole database in one
statement (about 4 s for 100 000 entries on a laptop); editing option
colours, formulas or totals does not.

### Concurrency

Each entry refresh takes a shared transaction advisory lock on its
database; a change of the indexed schema and each rebuild batch take it
exclusive. No path holding it exclusively then waits on an entry's row
lock, so no lock cycle with a concurrent cell save is possible.

## Reading it

`semantic_index_service::query(pool, viewer, query)` is the only read
path. It first asks the permission graph which databases the reader may
read, then looks only inside those. Entries inherit their database's
access, so this never over-returns. It returns entry ids and raw values;
a caller showing entries loads them through the usual per-reader path
(hidden relations stripped, computed columns computed).

No owner column is stored: grants change without any block write, so a
copied owner would diverge.

A date-range query over 100 000 entries runs in a few milliseconds
through the `(tag, value_date)` index.

## Rebuilding it

- **CLI:** `devotion-server reindex` (safe while the server runs).
- **App:** sidebar, *Rebuild search index*, with a progress bar.
  Routes: `POST /api/semantic-index/rebuild` (202, joins a running
  rebuild instead of starting another), `GET /api/semantic-index/status`.
  Any signed-in user; guest links and devices are refused. The status
  carries a progress fraction, never entry counts.

The rebuild never empties the table. It recomputes each database's
entries in batches of 1 000, each in a short transaction under the
database's exclusive lock, then one statement sweeps the rows of
entries that no longer qualify (that sweep, like a tag change on one
database, is a single statement under the server's 30 s statement
timeout: comfortable at household scale, to revisit near the ticket's
500 000-entry target). At every moment an entry's rows are its
old correct rows or its new correct rows, so queries stay correct during
the rebuild.

An entry a writer keeps locked is retried for about 30 s. If it is still
locked after that, the rebuild finishes every other entry, then reports
**failed** (the status shows it, `devotion-server reindex` exits with an
error): that entry may keep stale rows, so run the rebuild again.
