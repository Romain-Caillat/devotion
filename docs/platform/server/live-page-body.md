# Live page body

**State** : settled · 2026-09-26

**Resolves** : [No edit is lost in silence](../../rules/data/no-edit-lost-in-silence.md)

**Solution** : The server holds one document per page. Titles go through a save queue, bodies through that document.

**Diagram** :

```text
title -> save queue -> REST
body  -> server document -> content
```

**How** : Never call `updateBlock` for `title` / `content` from a component timer. The queue's timers outlive components (leaving a page flushes, it never cancels), mirrors unsaved edits in localStorage per user, and replays them only onto the value they were made on (`base`). Compare values with `serializeField`: JSONB reorders keys, plain `JSON.stringify` reports false conflicts. A body goes through the queue only when no live session runs (`liveBody.contentSaveMode`).

**A page body with a live document has one write source, that server-held document (`live_doc_service.rs`): `content` is derived from it, REST body writes are patched into it, and the client never seeds it nor sends the same edits both as Yjs and as REST (that doubles text).**

Traps around that document, each already cost a review round:

- A REST body write must carry the body it was edited from (`base` next to `properties`): the server merges only that writer's changes. Without it the body is taken as is, and a stale writer puts back everything others typed since.
- Never apply a peer's Yjs update straight to the room's document: yrs panics on some updates it decodes fine, and a panic inside a transaction half-applies it (its `Drop` commits). Updates are tried on the room's shadow copy first.
- Store the document's diff since the last save, never the merged raw updates: those keep the characters of text deleted inside the window.
- "Socket connected" is not "saved": the client keeps a local copy of every edit until a REST push is answered.

Reference: [page-history.md](../../page-history.md).

**Tickets** : none open
