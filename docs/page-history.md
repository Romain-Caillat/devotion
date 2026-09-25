# Page history

Every page and every database entry keeps its earlier versions, so an
erased paragraph, a bad paste or someone else's edit can be undone
long after the tab was closed. Nothing has to be exported beforehand.

## What is kept

- The title, the body and, for a database entry, its property values.
  Icon, cover, width and favourites are not versioned.
- One version per person per editing session: saves by the same person
  within ten minutes of the version's start extend it. A long session
  therefore still leaves a version every ten minutes.
- The first edit of a page that predates this feature first keeps the
  page as it was, marked as an earlier version with no author.
- Saves that change nothing (every open editor re-saves what it
  receives from the others) do not create a version.

## Who sees what

- Anyone who can read a page can open its history, with the author and
  time of each version. Share links cannot: a page shared by link shows
  only its current state.
- Restoring needs edit rights. It is done in the open editor and saved
  like any other edit, so everyone editing the page at the same moment
  sees the restored version, and the state it replaced becomes a
  version of its own (a restore can itself be undone).
- Values of a database property that has since been deleted are not
  brought back.

## Retention

History makes the database grow. Superseded versions are deleted once
they are older than the retention period; a page's current version is
always kept, however old.

| Variable | Default | Meaning |
|---|---|---|
| `DEVOTION_HISTORY_RETENTION_DAYS` | `90` | Days a version is kept after being superseded. `0` keeps everything. |

The purge runs a minute after the server starts, then every hour.
Backups include the history.
