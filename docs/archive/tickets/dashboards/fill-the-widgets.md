# `dashboards/fill-the-widgets` · doing (written and tested, real trial left)

**Why** — Database widgets said little: three lists were all called
"List" and showed bare titles, and a figure came with nothing to compare
it to.

**Scope** — `front/` only. The database's name is the title and opens it;
a visible "..." button opens the widget menu. A list shows a status and a
date, ticks its first checkbox column, and says how many entries it
leaves out. A count or a sum shows what each of the last six months
added. A calendar lists what comes next when it is small or on a phone,
and follows today. A note has real headings, visible links, and scrolls.
A failed refresh keeps the last data on screen, and says so. Live panels
do not change: an old server state shown as current would mislead.

**Steps** — Frame, list, figure, calendar, note, refresh; then checks on
a computer, a phone and the wall, in light and dark.

**Risks** — The months count when an entry was created, not a date it
holds: past values are not kept. Average, min and max show no months.
Filter, sort and columns chosen per widget need the server
(`validate_config` refuses them) and are left out.

**Done when** — Two lists of two databases can be told apart at a glance,
and `bun run test:front` and `bun run build:front` pass.

**Origin** — Owner's request, 26 Dec 2026.
