# `access/protect-values-and-show-rights` · doing (written and tested, real trial left)

**Why** — A design review of the dashboard, page editor, databases and
global calendar found actions that lost or exposed data without a word:
moving a protected date from the calendar replaced the encrypted value by
a readable one, a mistyped number erased the old one, dragging in the
timeline sent the 15th to the 1st. A reader could type into a page whose
changes were refused, and a guest who opened an entry was asked to sign in.

**Scope**
- *Protected values* — the server refuses a readable value over an
  encrypted one, whoever sends it, unless the person chose "Make
  ordinary". Emptying stays allowed. The global calendar no longer offers
  to move a protected date; restoring a version leaves it protected.
- *Lost values* — an unreadable number keeps the old one and says so; the
  timeline keeps the day; a dashboard figure counts every entry; a list
  shows the newest entries; importing into a page and removing an external
  calendar ask first.
- *Rights* — a reader gets pages, databases and dashboards read-only, with
  a mention. A role that is unknown (loading, offline) blocks nothing.
- *Guests* — entries of a shared database open inside the share; the
  controls that could only fail are gone.
- *Dead ends* — a relation changes with a click or a tap beside its title.
  Multi-select and File are not offered for a new column until they have an
  editor. The encryption labels that encrypted nothing are not offered;
  columns that carry one keep it.

**Done when** — From a phone, a protected date cannot be moved from the
calendar; a viewer opening a page sees "Read only" and no field; a share
link to a database opens its entries without signing in.

**Risks** — An app still running the previous version is refused "Make
ordinary" until it reloads; the value stays protected.

**Origin** — Design review of 25 Dec 2026, batch "data and access".
