# A page runs only Devotion's own code

**State** : settled · 2026-12-26

**Rule** : A script slipped into a page, by a note, a mail or a plugin, does not run, and the page can send data only to its own server.

**Diagram** :

```text
injected script -X-> run
page            ---> Devotion's server
                -X-> any other server
```

**Why** : Once unlocked, the key of protected values is in the page. A script there could read them all.

**Impacts** : No inline script, no `eval`, no library loaded from elsewhere. Images, videos and frames from other sites stay allowed, so an address can still leak through a picture.

**Resolved by** : [Content policy](../../platform/web-app/content-policy.md)
