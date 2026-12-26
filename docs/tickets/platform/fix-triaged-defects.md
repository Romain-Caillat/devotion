# platform/fix-triaged-defects · Fix the known defects and limits

**State** : to specify

**Implements** : to define with the specification

**Goal** : Each known defect or limit is fixed, or accepted by the owner and moved to [Standing deferrals](../../deferrals.md).

**Scope** :

- Check each first: the triage predates three months of work.
- Live views: a refused edit blocks live updates for good, a deletion is not announced, a revoked guest keeps the feed until the next request.
- Keyboard: no way to reschedule in the calendar, no access to the sidebar's menu.
- Screens: a wall does not recover from a network loss, an unknown address shows an empty page, renaming a database does not focus its title, the grid drifts when the sidebar folds.
- Server: ten widget edits at once can exhaust the connection pool. Two tabs renewing together may sign one out.

Limits written down when other work was delivered:

- Action button: a template page holding a database is inserted without its views.
- Embedded pages: each unfolded one opens its own connection, even off screen.
- Linked views: two people pasting the same view at once can leave an orphan copy.
- Assistant: question conversations are not kept, and the question widget has no settings dialog.
- Pinned answers: the title of a linked entry escapes the "keep nothing on this device" refusal.

**Done when** : Every item is fixed with its test, or closed with the reason.

**Start** : Lines marked "Vrai défaut" in the [triage](../../archive/deferred-triage.md).
