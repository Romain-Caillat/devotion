# Content policy

**State** : settled · 2026-12-26

**Resolves** : [A page runs only Devotion's own code](../../rules/protection/a-page-runs-only-our-code.md)

**Solution** : A Content-Security-Policy, sent by Caddy on the web and set in the Tauri configuration for the installed app.

**Diagram** :

```text
web            deploy/Caddyfile          connect: this server
installed app  src-tauri/tauri.conf.json connect: any https server (the person types it)
```

**How** : `script-src 'self'` alone. Never add `unsafe-inline` or `unsafe-eval` there: change the code that asks for it.

- A new outside service called from the page needs its address in `connect-src`, in both files.
- `style-src` allows inline styles, which the editor and the dashboard grid write. Tauri would add a nonce and cancel that, hence `dangerousDisableAssetCspModification`.
- The policy travels with the kept copy of the app: a browser gets a new one with the next build, not before.

**Limits** : The development server sends no policy. Test a change with the built app behind Caddy.

**Tickets** : none open
