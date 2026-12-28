# `dashboards/dashboards-from-agents` · doing (written and tested, real trial left)

**Why** — An agent could fill databases and pages but not show them at a
glance: every dashboard had to be built by hand, widget after widget.

**Scope** — Two tools on the connector. `create_dashboard` makes a title
and its widgets in one call; `update_dashboard` changes the title and
adds, sets, moves, resizes or removes widgets. All of a call is made, or
none of it. `search_titles` finds dashboards and `read_block` lists their
widgets. Same rules as the rest: a widget only shows a database the agent
may read; a dashboard the person made or edited waits for their approval,
each widget worded in the Tasks screen; "Undo" puts back the previous
widgets, or keeps a dashboard edited since. The live data itself is never
readable by an agent. Deleting a whole dashboard stays on screen.

**Risks** — The grid is 12 columns by 12 rows: eight live panels fill it.

**Done when** — Claude creates the server's live dashboard, then changes
it, without a click in the dashboard screen.

**Origin** — Conversation of 25 Dec 2026.
