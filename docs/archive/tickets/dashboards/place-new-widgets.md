# `dashboards/place-new-widgets` · doing (written and tested, real trial left)

**Why** — A widget added by hand, a pinned question and a widget put back
by Undo all landed at the top left, over what was there: the server always
gave them the same spot, and the grid shows spots as they are.

**Scope** — A new widget takes the first free spot, or the person is told
there is no room. Undo puts a removed widget back with its place and size.
A live panel arrives at the size its content needs. Dragging one widget
over another stays allowed, and dashboards already piled up are not
rearranged.

**Done when** — Adding three widgets in a row shows three widgets.

**Origin** — Conversation of 25 Dec 2026.
