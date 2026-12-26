# Every word on screen is translated

**State** : settled · 2026-09-10

**Rule** : Everything a person reads exists in French and in English, dates and amounts included, and the choice follows the account.

**Diagram** :

```text
key -> fr/<zone>.json
    -> en/<zone>.json
```

**Why** : The household speaks French. The code and its reviewers use English.

**Impacts** : Server errors travel as codes, and the screen words them.

**Resolved by** : [Error codes](../../platform/server/error-codes.md), [Interface text](../../platform/web-app/interface-text.md)
