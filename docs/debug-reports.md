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
| `elements[]` | `tag`, `id`, `classes`, `text` (short), `path` (a CSS selector that finds it again), `components` (nearest React components, innermost first; production builds: see "Components in production builds"), `rect` (viewport position and size in CSS px), `html` (`outerHTML`, truncated) |
| `context` | `url`, `route`, `pageId` (when on a page, database, dashboard or view), `viewport`, `userAgent`, `appVersion`, `commit` (full SHA, when the build knows it: see "Where the build information comes from"), `theme`, `language`, `console` (the last 20 errors and warnings since debug mode was on) |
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

In the Docker install: `docker compose exec -T server devotion-server
debug-reports --since 24h`. It needs `DATABASE_URL`, like the server.

Stdout carries the JSON and nothing else, so it pipes straight into
`jq`: log lines (of every command, and of the server itself) go to
stderr, uncoloured unless stderr is a terminal. The command only reads;
it runs no migration.

```bash
docker compose exec -T server devotion-server debug-reports --since 7d \
  | jq '.[] | {createdAt, prompt, commit: .context.commit}'
```

### Over HTTP

`GET /api/debug-reports?since=<RFC 3339>&limit=<n>` (administrators
only; anyone else gets 404). `POST /api/debug-reports` is what the
card sends.

## Finding the element again

`elements[].path` is a selector: `document.querySelector(path)` in the
browser console on the same route returns the element. `components`
names the React component to open in `front/src`; `html` and `text`
help when the markup has changed since.

`context.commit` is the commit the front was built from. Main may have
moved since the report: read `path` and `components` against that
commit (`git show <commit>:front/src/...`).

### Where the build information comes from

`front/build-plugins/buildInfo.ts` writes two `<meta>` tags into
`index.html`, which the report reads:

- `devotion-version`: `front/package.json`'s version, kept equal to
  `back/Cargo.toml`'s and the desktop app's by a test.
- `devotion-commit`: `DEVOTION_COMMIT` if set, else `git rev-parse
  HEAD`, else left out. The Docker build context has no `.git`
  (`.dockerignore`), so `docker-compose.yml` passes `DEVOTION_COMMIT` as
  a build argument of the web image, and `deploy/prod-deploy.sh` sets it
  to the commit it deploys. A manual `docker compose up --build` without
  it still builds, with no commit in the reports.

In development the dev server recomputes the commit on each page load:
after a commit, reloading the page is enough for reports to name it.

### Components in production builds

The minifier renames every function, and React only knows a component
by its function, so a production build would name nothing (or noise
such as `Jr`). `front/build-plugins/componentNames.ts` appends
`X.displayName ??= "X"` for each component declared at the top level
of `front/src/**/*.tsx`, and `describeElement.ts` trusts only
`displayName` outside development. Cost: about 7 KB raw, 2 KB gzipped
(0.1% of the bundle).

Not named: the vendored primitives of `front/src/components/ui/`
(`Button`, `DialogContent`…: naming them would keep their unused exports
in the bundle, and they say little), components declared inside another
function, and shapes other than `function X(`, `const X = (…) =>`,
`forwardRef` and `memo`. Libraries that set their own `displayName`
(Radix) still appear. Keeping every name instead (`output.keepNames`)
was measured at +7.5% raw, +4% gzipped, most of it for dependencies.
