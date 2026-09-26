# Saved views (global-query/save-global-views)

A saved view is a cross-database query (see `semantic-index.md`) kept
under a name. It shows in the sidebar's **Views** section and opens on
`/view/{id}`.

## Storage: a block, computed on open

A view is a block of type `global-view`:

```json
{ "title": "Due this quarter",
  "query": { "tags": ["is-deadline"],
             "conditions": [{ "kind": "date", "op": "gte", "value": "2026-10-01T00:00:00Z" }] } }
```

`query` has exactly the shape `POST /api/global-query` takes. The view
stores the **question only, never the answer**: every open asks it
again through the semantic index. We chose this over a materialised
result kept up to date because:

- the index already answers a date-range query over 100 000 entries in
  a few milliseconds, so there is nothing to save by caching;
- a cached answer would need a writer on every entry save and a
  per-reader copy (see below), a second source of truth that can drift;
- a closed view costs nothing.

Being a block, a view reuses the sidebar tree, the trash (and its
restore), realtime events and the permission graph. Migration 030
widens the sidebar tree index to the new kind.

## Access

- A view is a top-level block **owned by its creator** (an `owner`
  tuple): private until shared through the usual Share dialog.
- **The answer is computed for whoever opens the view, with that
  reader's access, never with the owner's.** Sharing a view shares the
  question; each reader sees only entries of databases they can read
  themselves. This is load-bearing: a materialised answer, or one
  computed as the owner, would leak the owner's data to every reader.
- An unknown id, a block that is not a view, and a view the caller
  cannot read all answer 404.
- The routes are outside `/api/blocks/`, so a restricted device (wall)
  gets 404 on all of them, like `/api/global-query`. A guest share link
  to a view shows "not found" in the guest page for now.

## Routes

| Route | Check | Does |
|---|---|---|
| `POST /api/global-views` `{ title?, query? }` | signed-in user | creates a view (default: deadlines and events) |
| `GET /api/global-views/{id}/results` | read on the view | the stored query, answered now for the caller |
| `PUT /api/global-views/{id}/query` | write on the view | replaces the query, keeps every other key |

Rename, trash and restore use the generic block routes. The generic
`PATCH /api/blocks/{id}` refuses the `query` key: the query has one
validated write path. The stored query is re-validated at every open.

## Live updates

The view page listens to block changes and asks again (debounced) when
an entry of any database, a database, or the view itself changes.

## Known limits

- Dates are absolute. A "next 30 days" view needs relative dates, not
  built yet.
- A view has no parent: it cannot be nested in a page, moved or
  duplicated.
