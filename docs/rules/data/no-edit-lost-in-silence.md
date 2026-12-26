# No edit is lost in silence

**State** : settled · 2026-09-10

**Rule** : What a person typed is either saved, waiting visibly, or kept as a version they can recover.

**Diagram** :

```text
edit -> saved
     -> waiting (counter)
     -> refused -> kept in "To recover"
```

**Why** : People stop trusting a tool that loses one sentence.

**Impacts** : Two writers on one value: the last sent wins and the other is kept. Text merges character by character.

**Resolved by** : [Live page body](../../platform/server/live-page-body.md), [Replays seen by the server](../../platform/offline/server-replays.md), [Editor](../../platform/web-app/editor.md), [Embedded pages](../../platform/web-app/embedded-page.md)
