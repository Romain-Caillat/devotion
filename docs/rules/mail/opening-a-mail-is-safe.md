# Opening a mail is safe

**State** : settled · 2026-10-02

**Rule** : A mail shows its layout, runs nothing, and tells its sender nothing until the person asks for its remote images.

**Diagram** :

```text
mail -> cleaned -> frame without scripts
remote images -> on request, through the server
```

**Why** : A mail is written by a stranger.

**Impacts** : Remote images are fetched by the server, so the sender never sees the device.

**Resolved by** : [Reading a mail](../../platform/mail/mail-reading.md)
