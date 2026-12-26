# Dashboard grid

**State** : settled · 2026-09-10

**Resolves** : [Live updates never move what a hand is on](../../rules/interface/live-updates-spare-the-hand.md)

**Solution** : Twelve columns, four units, and a feed paused while the layout is edited.

**Diagram** :

```text
x + w*3 <= 12
```

**How** : One layout unit of `w` renders as **3 grid columns** of 12. The boundary rule is therefore `x + w*3 <= 12`, not `x + w <= 12`. The naive rule let a widget pass validation and render off-grid. `block_service::validate_geometry_fields` is the single source of truth for the caps (`w`, `h` in 1..=4).

*Realtime must be paused during local edits*

Cross-tab UPDATE events clobber in-progress user edits. Layout edit-mode pauses its subscription through a ref. Any future direct-manipulation surface needs the same guard.

Reference: [live-widgets.md](../../live-widgets.md).

**Tickets** : [`trials/try-screens-on-a-computer`](../../tickets/trials/try-screens-on-a-computer.md)
