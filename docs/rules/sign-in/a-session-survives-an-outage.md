# A session survives an outage

**State** : settled · 2026-09-10

**Rule** : Losing the network or restarting the server never signs anyone out. Only a refusal by the server does.

**Diagram** :

```text
no answer -> retry
401 on refresh -> signed out
```

**Why** : Being signed out for a network cut reads as lost data.

**Impacts** : Every client path that renews a session must go through the one shared renewal.

**Resolved by** : [Session renewal](../../platform/sign-in/session-renewal.md)
