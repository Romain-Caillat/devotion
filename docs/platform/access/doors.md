# Doors: identity, then role

**State** : settled · 2026-09-25

**Resolves** : [Everything is closed unless opened](../../rules/access/closed-by-default.md), [Rights follow the page tree](../../rules/access/rights-follow-the-page-tree.md)

**Solution** : The middleware settles who is calling, and each handler asks for a role on its block.

**Diagram** :

```text
is_public | device_route | Access::read/write/own
```

**How** : The middleware (`middleware/auth.rs`) refuses any request without a valid identity unless its route is on `is_public` (auth, health probes, first-run setup, device pairing, CalDAV/CardDAV (which authenticate themselves with app passwords), GraphiQL in debug). **A new route is private unless added there.** Files are no longer public: they are served only through a short-lived signed URL (`docs/file-urls.md`). A restricted device reaches only the closed list in `device_route`: a new read route a wall needs must be added there too.

Handlers take the `api::rest::access::Access` extractor and call `read` / `write` / `own` on the target block (plus `write` on a new parent, `read` on a widget's data source). Lists go through `Access::visible`. GraphQL uses `read_gate_single` / `read_filter_blocks`. A check placed **before** validation is deliberate: an unknown id and an unreadable one must both 404.

Moving a block to another parent takes its **owner**, not an editor: roles come down from the parent, so whoever picks the parent picks who owns the block. Reordering in place stays an edit.

The two WebSocket routes (`/api/collab/{id}`, `/api/graphql/ws`) take the access token as `?access_token=` because the browser API cannot send headers. The frontend renews the 15-minute token every 10 minutes so reconnects stay valid.

**Group membership:** only `users.is_admin` adds/removes members (`ensure_group_access`, before body validation: non-member 404, member 403 `INSUFFICIENT_ROLE_TO_MANAGE_GROUP`); `/api/permissions*`, `/api/groups*`, `/api/users` are user-only (guests/devices 401); revoke is capped at the caller's own role like grant.

Reference: [request-flow.md](../../request-flow.md), [devices.md](../../devices.md), [file-urls.md](../../file-urls.md).

**Tickets** : none open
