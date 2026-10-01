# Devices

`access/register-devices` + `access/enforce-device-scope`. Code:
`back/src/services/device_service.rs`, the device step of
`back/src/middleware/auth.rs`, the `Device` arms of
`permission_service::ensure_*`, `front/src/features/devices/`.

## Two kinds

| | Trusted | Restricted |
|---|---|---|
| For | the owner's phone, laptop | a wall display, a shared tablet |
| Pairing gives | an ordinary session for the owner, tagged `sessions.device_id` | a permanent device token |
| Identity | `SubjectType::User` (`device_id` set) | `SubjectType::Device`, `subject_id` = **device id** |
| Sees | everything its owner sees | its allowlist ∩ what its owner sees |
| Writes | as its owner | only with an allowed action, inside allowed databases its owner can edit |

A restricted device's `subject_id` is never the owner's id on purpose: any
code path that mistakes it for a user finds no tuple and denies.

## Pairing

1. The owner registers the device (`POST /api/devices`); the response
   carries a pairing link `/pair/<code>`, shown once.
2. The link is opened on the device; the page calls the public
   `POST /api/devices/pair`. The code is CSPRNG, full-length (no rate
   limiting exists, so no 6-digit code), HMAC-hashed at rest, single-use
   and valid 15 minutes. A lost or expired link can be renewed while the
   device has not paired.
3. Trusted: the response is a sign-in (refresh cookie + access token).
   Restricted: the token is set as the HttpOnly `devotion_device` cookie
   (`Path=/api`, `SameSite=Strict`), never exposed to script.

No QR image yet: the owner copies the link to the device.

## Enforcement (restricted)

- **Opt-in per request.** The cookie counts only when the request says it
  speaks for the device: `X-Device: 1`, or `?device=1` on the GraphQL
  WebSocket upgrade. The same browser can be used normally; a revoked
  kiosk cookie never blocks sign-in (public routes skip the device step).
- **Route gate** (`middleware::auth::device_route`), independent of the
  block named, so a refusal leaks nothing:
  - reads (`GET /api/blocks/…`, GraphQL, files, `GET /api/devices/me`) →
    object-level gate;
  - `POST /api/blocks/{id}/entries` → needs `create_entry`,
    `PATCH /api/blocks/{id}/values` → needs `update_entry`;
  - any other content write → 403 `READONLY_DEVICE`;
  - everything else — sharing, permissions, members, devices, backups,
    export, history, trash, uploads, live editing, **and any route added
    later** → 404. The list is closed on purpose: a new read route a wall
    needs (say, a signed file URL outside `/api/files/`) must be added to
    `device_route` explicitly.
- **Object gate.** The token is resolved on every request; the owner's
  current access is intersected there and stored in the identity:
  `scoped_blocks` = readable anchors (allowed databases + dashboards the
  owner can read, descendants follow), `allowed_databases` = writable
  databases (owner is Editor, device holds a write action). Every read
  path already goes through `ensure_can_read` (`Access::read/visible`,
  hidden relations, computed columns, GraphQL gates, subscriptions).
- **Protection levels**: decided, not implemented (see
  `docs/security-model.md`). Restricted devices and guest links never
  hold `K_secret` or `K_yubikey`, so Secret and YubiKey fields show
  their clear preview only. `access/enforce-encryption-tiers` adds this
  as the third filter in the same `Device` arm; the old per-block
  `encryption_tier` column was dropped (migration 045).

## Revocation

`DELETE /api/devices/{id}` clears the token and the pairing code and
revokes the device's sessions in one transaction. The next REST request
gets 401 `INVALID_DEVICE_TOKEN` (trusted: `INVALID_ACCESS_TOKEN`), an
open subscription ends at its next event, and the wall's 30-second
heartbeat blanks the screen and forgets the cookie.

Last activity: restricted devices at most once a minute per request;
trusted devices at each token refresh (every ~10 minutes while open).
