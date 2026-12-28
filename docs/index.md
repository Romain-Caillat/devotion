# Documentation map

[Vision](vision.md) gives the project on one page. The rest is one chain, from what Devotion
guarantees to the work that remains.

```text
Rule  -- Resolved by --> Sheet -- Tickets -----> Ticket
Rule  <------ Resolves -- Sheet <----- Implements -- Ticket
```

## House rules

- One fact lives on one page. Cite it by page title or heading name, never by number.
- A decision made in conversation becomes a page in the same commit, and a line in `MEMORY.md`.
- Rewrite a changed page in place. Git keeps the history.
- A ticket holds what is left to do, never what was done. When it is finished, move it to
  `archive/tickets/<epic>/` and add its line to `archive/tickets/<epic>.md`.
- Written, tested, but never tried for real: close the ticket and add the trial to `tickets/trials/`.

## Rules

| Domain | What it covers |
|---|---|
| [Sign-in](rules/sign-in/index.md) | Who gets in, and how a session lives |
| [Access](rules/access/index.md) | Who sees and changes what |
| [Protection](rules/protection/index.md) | Values the server cannot read |
| [Data](rules/data/index.md) | Blocks, edits, computed values, backups |
| [Offline](rules/offline/index.md) | Working without the network |
| [Assistant](rules/assistant/index.md) | Models, tasks and outside agents |
| [Mail](rules/mail/index.md) | Mailboxes |
| [Plugins](rules/plugins/index.md) | Services outside Devotion |
| [Calendar](rules/calendar/index.md) | Calendars and contacts on the phone |
| [Interface](rules/interface/index.md) | Screens, menus, words |
| [Code](rules/code/index.md) | How the code is organised |

## Platform

| Piece | What runs |
|---|---|
| [Server](platform/server/index.md) | Rust server: layers, storage, search |
| [Access](platform/access/index.md) | Permission graph and doors |
| [Sign-in](platform/sign-in/index.md) | Passkeys, tokens, sessions |
| [Protection](platform/protection/index.md) | Encryption of values and files |
| [Operations](platform/operations/index.md) | Backups and cleaning |
| [Assistant](platform/assistant/index.md) | Model engine, questions, tasks |
| [Agents](platform/agents/index.md) | MCP door for outside agents |
| [Mail](platform/mail/index.md) | Copy, reading and sending |
| [Offline](platform/offline/index.md) | Vault, queue, catch-up |
| [Plugins](platform/plugins/index.md) | Calls to plugins |
| [Calendar](platform/calendar/index.md) | CalDAV and CardDAV |
| [Web app](platform/web-app/index.md) | React interface and editor |

## Work

[Tickets](tickets/index.md) lists the open work. [The archive](archive/README.md) keeps what shipped.

## Guides

| Page | For |
|---|---|
| [install.md](install.md) | Install, update and roll back |
| [backup.md](backup.md) | Back up and restore |
| [continuous-deployment.md](continuous-deployment.md) | How `main` reaches production |
| [export.md](export.md) | Export one's data |
| [import.md](import.md) | Import from Notion, Markdown or CSV |
| [debug-reports.md](debug-reports.md) | Report a defect from the screen |

## Reference

Long pages behind the sheets: protocols, tables, designs.

| Page | Content |
|---|---|
| [security-model.md](security-model.md) | Security layers and protected values |
| [zero-knowledge-recovery.md](zero-knowledge-recovery.md) | Recovery of protected values |
| [passkeys.md](passkeys.md) | Passkeys and new devices |
| [devices.md](devices.md) | Trusted and restricted devices |
| [file-urls.md](file-urls.md) | Signed file addresses |
| [audit-log.md](audit-log.md) | What the audit log records |
| [permission-gaps.md](permission-gaps.md) | Permission gaps, April 2026 registry |
| [request-flow.md](request-flow.md) | Path of a request, April 2026 design |
| [semantic-index.md](semantic-index.md) | Index across databases |
| [global-views.md](global-views.md) | Saved views |
| [computed-columns.md](computed-columns.md) | Formulas, rollups, totals |
| [page-history.md](page-history.md) | Page versions |
| [mailboxes.md](mailboxes.md) | Mailboxes |
| [caldav.md](caldav.md) | Calendars served |
| [carddav.md](carddav.md) | Contacts served |
| [external-calendars.md](external-calendars.md) | Calendars read from elsewhere |
| [live-widgets.md](live-widgets.md) | Live panels and their collector |
| [plugins.md](plugins.md) | Plugin protocol |
| [deferrals.md](deferrals.md) | Work postponed on purpose, and why |

## Templates

Start with `# Title`. Leave a blank line before each field, written
`**Name** : value`. Keep pages to 45 lines, fences to 15 content lines,
and bullet lists to five consecutive items.

### Rule in `rules/<domain>/`

A rule describes what the system guarantees. **Details** and **Example** are
optional. Use **Question**, **Options**, **Recommendation** in place of
**Rule** to record an open decision.

````markdown
# Exports preserve column order

**State** : settled · 2026-01-15

**Rule** : A CSV export lists columns in the order selected by the user.

**Diagram** :

```text
Selected columns [Name, Date] -> CSV header Name,Date
```

**Example** : Selecting Date before Name gives the header Date,Name.

**Why** : Users can reuse the same column mapping in their import tools.

**Impacts** : The export worker must preserve the order supplied by the request.

**Resolved by** : [CSV column mapping](../../platform/export-worker/csv-column-mapping.md)
````

### Sheet in `platform/<piece>/`

A sheet describes how a running piece makes the rule true. **How**, **Limits**
and **Why** are optional. A sheet can use the same open-decision fields in
place of **Solution**.

````markdown
# CSV column mapping

**State** : provisional · 2026-01-15

**Resolves** : [Exports preserve column order](../../rules/exports/exports-preserve-column-order.md)

**Solution** : The export worker writes the CSV header and rows from the same ordered list of columns.

**Diagram** :

```text
Request columns -> ordered column list -> header and rows
```

**How** : Read each row's values in the order of the list.

**Tickets** : [`exports/keep-column-order`](../../tickets/exports/keep-column-order.md)
````

### Ticket in `tickets/<epic>/<verb-object>.md`

A ticket describes verifiable work. Its title is
`# epic/verb-object · Goal`, never a number, and its file carries the same name. **Diagram** is optional.

````markdown
# exports/keep-column-order · Keep selected column order in CSV exports

**State** : to do · First release

**Implements** : [CSV column mapping](../../platform/export-worker/csv-column-mapping.md)

**Goal** : A user can select any column order and see it in the downloaded CSV.

**Scope** :

- Pass the ordered column list to the export worker.
- Use that list to write the header and each row.

**Done when** : Exporting Date before Name yields the header Date,Name and values in that order in every row.

**Start** : Use the existing CSV writer and the column list from the export request.
````

## States

```text
Rule and sheet: to define -> provisional · date -> settled · date
Ticket:         to specify -> to do -> in progress -> archive/tickets/
                                          |
                                          +-> blocked · reason
```

Append a milestone to any ticket state with ` · <milestone>`. Move a finished
ticket to [the archive](archive/README.md) under `archive/tickets/`. Remove it
from the sheet's list of open tickets and regenerate the indexes.

## Checks

Run from the project root.

```sh
python3 scripts/doc_kit.py index --write
python3 scripts/doc_kit.py check
python3 scripts/doc_kit.py citations --check
```
