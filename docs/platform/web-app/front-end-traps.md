# Front-end traps

**State** : settled · 2026-10-02

**Resolves** : no product rule, a build constraint

**Solution** : Three traps in the build and the styles that fail without an error.

**Diagram** :

```text
lazy chunk | contain | sr-only
```

**How** : Route-level `React.lazy` made the bundler emit two copies of `sonner`, each with its own internal `toastStore`. The eager `<Toaster />` never reads the store the lazy chunk writes to, so every toast from a lazy route is silently dropped. Server actions still succeed — the failure is invisible.

Any library holding module-level state (toasts, stores, singletons) must be forced into a shared chunk. Check this whenever a new lazy boundary lands.

*Tailwind v4 has no `contain-*` utility*

`contain: layout paint` is applied via inline `style` on `EditorContainer` and `DashboardGrid`. That is intentional, not a TODO waiting for cleanup.

*`sr-only` inside a scroll area that is not positioned*

`sr-only` is `position: absolute`. In a list that scrolls but has no positioned ancestor, each hidden label sits at its row's place below the scroll area and stretches the **document**: the Mails page grew to 4516 px for a 768 px window and the whole app scrolled. A scroll area holding `sr-only` elements gets `relative`.

**Tickets** : none open
