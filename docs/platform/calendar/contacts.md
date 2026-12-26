# Contacts served to the phone

**State** : settled · 2026-09-27

**Resolves** : [Only chosen columns leave for the phone's calendar](../../rules/calendar/only-chosen-columns-leave.md)

**Solution** : A database of people syncs both ways, each entry keeping the name the phone gave it.

**Diagram** :

```text
entry.dav {name, uid} <-> phone
```

**How** : CardDAV apps choose a new contact's file name and expect it back byte for byte (`docs/carddav.md`). It lives in the entry's top-level `dav` property (`{name, uid}`), written in the same insert as the entry (`collection_service::create_entry_with`). The generic PATCH must keep refusing the key, and any path that copies an entry's `properties` wholesale must drop it (`duplicate_page` does): two entries with one name make one of them unreachable from the phone.

Reference: [carddav.md](../../carddav.md).

**Tickets** : [`trials/try-the-iphone`](../../tickets/trials/try-the-iphone.md)
