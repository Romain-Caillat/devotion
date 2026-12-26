# Tokens

**State** : settled · 2026-09-10

**Resolves** : [A stolen database opens no session](../../rules/sign-in/stolen-data-opens-no-session.md)

**Solution** : Every secret is stored as an HMAC under a key kept outside the database.

**Diagram** :

```text
HMAC-SHA256(DEVOTION_TOKEN_HMAC_KEY, token)
```

**How** : Session tokens and share tokens are stored as **HMAC-SHA256** hashes (key from `DEVOTION_TOKEN_HMAC_KEY`; per-process random + warning if absent). A database dump must never yield a usable token. There are no user-chosen passwords: pairing codes, recovery links, CalDAV app passwords and new-device request secrets are random and stored as the same HMAC; passkeys store only public keys. A token minted outside the server process (`devotion-server recover`) must refuse without `DEVOTION_TOKEN_HMAC_KEY`: each process's fallback key is random, so the server would never recognise it.

**Tickets** : none open
