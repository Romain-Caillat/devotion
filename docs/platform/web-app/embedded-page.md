# Embedded pages

**State** : settled · 2026-09-27

**Resolves** : [No edit is lost in silence](../../rules/data/no-edit-lost-in-silence.md)

**Solution** : An embedded page is a second editor on the target's own live document.

**Diagram** :

```text
page A [ editor on page B's document ]
```

**How** : The editable embedded page (editor/embed-editable-pages) keeps the old node type and field (`synced_block`, `sourcePageId`). Page bodies are server-held Yjs documents, so renaming a node type means rewriting every stored document; a SQL pass over `content` would be undone by the next save. Do not "rename it properly".

Its body is a second `PlateEditor` (`embedded`) on the target's own live document. Anything reacting to an editor event must act on the page that editor belongs to (`LinkedViewPlugin.hostPageId`, `editorFlush`), never the route's page: a slash command typed in an embedded page otherwise creates its sub-page under the page open.

**Tickets** : [`trials/try-screens-on-a-computer`](../../tickets/trials/try-screens-on-a-computer.md)
