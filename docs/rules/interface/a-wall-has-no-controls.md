# A wall display has no app around it

**State** : settled · 2026-09-10

**Rule** : A wall, the sign-in page and a guest page never load the sidebar, search or global shortcuts.

**Diagram** :

```text
/wall  /login  /share : siblings of the app
```

**Why** : A visitor at the wall must have nothing to open.

**Impacts** : These pages stay outside the app's layout in the router.

**Resolved by** : [Pages without the app around them](../../platform/web-app/chromeless-pages.md)
