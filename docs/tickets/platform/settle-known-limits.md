# platform/settle-known-limits · Fix or accept the limits left by delivered work

**State** : to specify

**Implements** : to define with the specification

**Goal** : Each limit written down at delivery is fixed, or accepted by the owner and moved to [Standing deferrals](../../deferrals.md).

**Scope** :

- Action button: a template page holding a database is inserted without its views, and reading a template while it is typed has no test.
- Embedded pages: each unfolded one opens its own connection, even off screen.
- Linked views: two people pasting the same view at once can leave an orphan copy.
- Assistant: question conversations are not kept, and the question widget has no settings dialog.

Two more, on what is read again or kept:

- Pinned answers: the title of a linked entry escapes the "keep nothing on this device" refusal.
- Mails: remote images are asked for again at each reading.

**Done when** : No line above is left without a fix or a decision.

**Start** : The "Reste" paragraph of each [archived ticket](../../archive/README.md): `editor/*`, `databases/embed-linked-views`, `intelligence/answer-questions`, `work-in-my-space`, `cache-model-calls`, `capture/read-mails-as-sent`.
