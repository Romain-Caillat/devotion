# A stolen database opens no session

**State** : settled · 2026-09-10

**Rule** : No usable token, code or link can be read from the database or from a backup of it.

**Diagram** :

```text
token -> HMAC -> database
database -X-> token
```

**Why** : A dump travels: it is copied, archived and restored elsewhere.

**Impacts** : The signing key lives outside the database and must follow every restore.

**Resolved by** : [Tokens](../../platform/sign-in/tokens.md)
