# Sign-in from the installed app

**State** : settled · 2026-10-02

**Resolves** : [Nobody signs in with a password](../../rules/sign-in/no-sign-in-password.md)

**Solution** : The iPhone app opens the system sheet on the server's page and trades a one-time code.

**Diagram** :

```text
app -> system sheet -> passkey -> code -> app
```

**How** : Its page is `tauri://localhost`, not the server's domain: the platform refuses the passkeys bound to that domain there (access/sign-in-from-app). The iPhone app signs in through the system sheet on `/app-sign-in` and a one-time code bound to the app's secret (PKCE S256), traded at `/api/auth/app-sign-in/exchange`. Never widen the `devotion://` link handler for it (the sheet catches its own return; `app_link.rs` keeps accepting `open/…` only), and never keep the code anywhere but the in-memory ceremony table.

**Tickets** : [`platform/work-offline`](../../tickets/platform/work-offline.md), [`platform/integrate-with-os`](../../tickets/platform/integrate-with-os.md), [`platform/ship-native-apps`](../../tickets/platform/ship-native-apps.md)
