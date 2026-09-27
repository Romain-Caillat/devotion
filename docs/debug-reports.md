# Debug reports

`platform/report-ui-feedback`. A way to point at a part of the screen
and say what is wrong with it, so that a development agent (a Claude
session in this repository) can find the exact element without a vague
description.

## For the person reporting

1. Settings → Developer → turn **Debug mode** on. The choice is kept in
   this browser only (not in the account).
2. A **Debug** button appears at the bottom of the sidebar. Click it: the
   element under the pointer is outlined; click to choose it, `Esc` to
   cancel. The app itself is not clicked while picking.
3. A card lists the chosen elements. **Add element** picks more (up to
   ten), the cross removes one. Write what should change, then **Send**.

## What a report holds

Stored in the `debug_reports` table (migration 036), never in anyone's
pages, search or export.

| Field | Content |
| --- | --- |
| `id`, `createdAt` | set by the server |
| `userId`, `userEmail` | the sender, set by the server (`userId` becomes null if the member is removed; the email stays) |
| `prompt` | what the person wrote |
| `elements[]` | `tag`, `id`, `classes`, `text` (short), `path` (a CSS selector that finds it again), `components` (nearest React components, innermost first, development builds only), `rect` (viewport position and size in CSS px), `html` (`outerHTML`, truncated) |
| `context` | `url`, `route`, `pageId` (when on a page, database, dashboard or view), `viewport`, `userAgent`, `appVersion`, `commit` (when the build knows it), `theme`, `language`, `console` (the last 20 errors and warnings since debug mode was on) |
| `serverVersion` | the backend's version |

Share links, pairing links, signed file addresses and bearer tokens are
masked (`REDACTED`) before anything is stored.

A member may send 30 reports per 10 minutes (429 `TOO_MANY_ATTEMPTS`
past that). Restricted devices and share-link guests cannot send.

## For an agent: reading the reports

### Development: the folder

With `DEVOTION_DEBUG_REPORTS_DIR=./debug-reports` in `.env` (the default
in `.env.example`; the server runs from the repository root), every
report is also written as one file:

```
debug-reports/<UTC timestamp>-<id>.json
```

File names sort by time, so the newest is last:

```bash
ls debug-reports | tail -1
cat "debug-reports/$(ls debug-reports | tail -1)"
```

The folder is git-ignored. A file is written under a temporary
`.…partial` name and renamed, so a reader never sees half of one. If the
folder cannot be written the report is still in the table (the server
logs a warning).

### Production: the command

```bash
devotion-server debug-reports                 # newest 100, JSON array
devotion-server debug-reports --since 24h     # also 30m, 7d, 2026-09-27, or RFC 3339
devotion-server debug-reports --since 7d --limit 500
```

In the Docker install: `docker compose exec server devotion-server
debug-reports --since 24h`. It needs `DATABASE_URL`, like the server.

### Over HTTP

`GET /api/debug-reports?since=<RFC 3339>&limit=<n>` (administrators
only; anyone else gets 404). `POST /api/debug-reports` is what the
card sends.

## Finding the element again

`elements[].path` is a selector: `document.querySelector(path)` in the
browser console on the same route returns the element. `components`
names the React component to open in `front/src`; `html` and `text`
help when the markup has changed since.
