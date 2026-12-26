# platform/fix-triaged-defects · Fix the defects left by the September triage

**State** : to specify

**Implements** : to define with the specification

**Goal** : The defects found true in September 2026 are fixed or closed.

**Scope** :

- Check each first: the triage predates three months of work.
- Live views: a refused edit blocks live updates for good, a deletion is not announced, a revoked guest keeps the feed until the next request.
- Keyboard: no way to reschedule in the calendar, no access to the sidebar's menu.
- Screens: a wall does not recover from a network loss, an unknown address shows an empty page, renaming a database does not focus its title, the grid drifts when the sidebar folds.
- Server: ten widget edits at once can exhaust the connection pool. Two tabs renewing together may sign one out.

**Done when** : Every item is fixed with its test, or closed with the reason.

**Start** : Lines marked "Vrai défaut" in the [triage](../../archive/deferred-triage.md).
