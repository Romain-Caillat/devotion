# Live updates never move what a hand is on

**State** : settled · 2026-09-10

**Rule** : A change made elsewhere shows at once, except on what the person is editing or dragging.

**Diagram** :

```text
remote change -> screen
               -X-> element being edited
```

**Why** : An update that lands under the finger undoes the gesture.

**Impacts** : Every direct-manipulation screen must pause its live feed.

**Resolved by** : [Dashboard grid](../../platform/web-app/dashboard-grid.md)
