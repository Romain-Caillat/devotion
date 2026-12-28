# Replays seen by the server

**State** : settled · 2026-09-28

**Resolves** : [Devotion works without the network](../../rules/offline/works-without-the-network.md), [No edit is lost in silence](../../rules/data/no-edit-lost-in-silence.md)

**Solution** : A client-chosen id makes a create repeatable, and an overwritten value keeps its own version.

**Diagram** :

```text
same id, same author -> existing block, 200
```

**How** : (platform/work-offline, server half.) Each rule is silent when broken:

- **A client-chosen id never probes existence.** Creates insert with `ON CONFLICT (id) DO NOTHING` (a plain insert's unique violation is a distinct 400) and resolve a taken id in `block_service::resolve_replayed_create`: same author (`blocks.created_by`, written by these creates only), same parent, alive page → the existing block, 200; anything else → `replay_refused()`, byte-identical to `ensure_can_read`'s 404.
- **A superseded value keeps its own version.** A write that overwrote a value it was not made on records through `history_service::record_superseding_in_tx`, never `record_in_tx`: extending the open editing window would rewrite the very version holding the loser.
- **`superseded` leaves outside the entry, so it takes the entry's filter** (`visible_superseded` → `hide_one`): no ciphertext to a keyless caller, no link to an unreadable entry.
- **`updated_at` is the transaction's start time.** A delta cursor built from it can pass a write that commits late; `changedSince.resumeFrom` therefore stays `offline_service::RESUME_OVERLAP` behind now. Never hand out a sync point closer to now.

**Tickets** : [`trials/try-two-devices`](../../tickets/trials/try-two-devices.md)
