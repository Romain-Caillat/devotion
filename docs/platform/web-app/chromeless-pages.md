# Pages without the app around them

**State** : settled · 2026-09-10

**Resolves** : [A wall display has no app around it](../../rules/interface/a-wall-has-no-controls.md)

**Solution** : Walls, sign-in and guest pages are separate routes, and a class on the page scales the wall.

**Diagram** :

```text
/* (Layout)   /wall   /login   /share
```

**How** : `/wall/:id`, `/login`, and `/share/:token` are **siblings** of the catch-all route, never nested under `<Layout>`. That is the structural guarantee that the sidebar, the search palette, and the global key handlers never mount. A `hideChrome` prop would be a lie — the components would still mount and bind keys.

*Global rem scaling needs a class on `<html>`*

Wall mode scales every rem-based utility at once via `html.wall { font-size: 24px }`. Per-element overrides were rejected: too many surfaces, guaranteed drift.

**Tickets** : none open
