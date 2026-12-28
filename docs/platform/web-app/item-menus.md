# Item menus

**State** : settled · 2026-09-10

**Resolves** : [One gesture opens every item's menu](../../rules/interface/one-gesture-opens-every-menu.md)

**Solution** : One shared menu component, with four named exceptions.

**Diagram** :

```text
components/ui/item-menu.tsx
```

**How** : 

- **Item menus.** An item's actions (tab, row, card, event, list entry) open by right-click, long press and Shift+F10 / Menu key, through `components/ui/item-menu.tsx` (database entries: `features/database/EntryMenu.tsx`). Never a "..." button on the item, never a hover-only control. Exception: the page header menu, because the title is editable text and must keep the native menu. Exception: a dashboard widget's header also has a "..." button (same menu), because nothing else hints at the only way to set it up. A long press on a drag grip means drag, not menu. Exception: the editor's block grip and table row grip open their menu on long press, because the editor's drag-and-drop is mouse-only; moving the finger cancels the hold.

**Tickets** : [`platform/unify-item-menus`](../../tickets/platform/unify-item-menus.md), [`trials/try-the-iphone`](../../tickets/trials/try-the-iphone.md)
