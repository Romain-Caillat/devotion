# Everything is closed unless opened

**State** : settled · 2026-09-10

**Rule** : A request without an identity is refused, and an identity only reaches what its role allows.

**Diagram** :

```text
request -> identity? -> role on the block? -> answer
              no            no
              401           404
```

**Why** : A forgotten check must fail closed.

**Impacts** : A new route is private until someone lists it as public. A new read a wall needs must be listed too.

**Resolved by** : [Guests](../../platform/access/guests.md), [Doors: identity, then role](../../platform/access/doors.md), [The agents' door](../../platform/agents/the-mcp-door.md)
