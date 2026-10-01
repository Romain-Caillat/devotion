# Audit log

`access/build-audit-log` — an append-only journal of security-relevant
events, readable by instance administrators only.

## What is recorded

| Event | When | Actor | Object |
|---|---|---|---|
| `sign_in` | a sign-in succeeds (`method`: `passkey` with the passkey's name, or `recovery`; `setup` on the owner's first-run sign-in). Rows without a method are password sign-ins from before they were removed | the user | — |
| `sign_in_failed` | a passkey is refused (`method: passkey`, labelled with no email). Older rows: a wrong password, labelled with the typed email | `anonymous` | — |
| `passkey_added` / `passkey_removed` | a passkey is added (name; `setup` for the owner's first, `recovery` through a recovery link) / removed (name; `keyCopies`: level and version of the protection-key copies it took with it) | the user | — |
| `key_copies_added` | copies of a protection key are stored, one batch under one gesture (`holder`: `passkey` with `passkeyId` and `passkey` name, or `recovery_card`; `copies`: id, level, key version; `approvedWith` / `approvedWithId`: the passkey that confirmed) | the user | — |
| `recovery_card_replaced` | a new recovery card replaces the old one, whose words open nothing any more (same details) | the user | — |
| `key_copy_removed` | one copy is removed (same details) | the user | — |
| `recovery_link_issued` | `devotion-server recover` mints a link (`account`, `userId`) | `system` | — |
| `recovery_link_used` | a recovery link registers a new passkey (device name) | the user | — |
| `device_requested` | a new device asks to be let in (coarse description, whether the email is a known account) | the account's user, or `anonymous` labelled with the typed email | — |
| `device_request_approved` / `device_request_denied` | a trusted device approves (name, kind, actions) / declines a request | the user | — |
| `permission_granted` / `permission_revoked` | a grant is created / revoked (cascaded ids in `details`) | the user | the block |
| `group_member_added` / `group_member_removed` | household membership changes | the caller | — |
| `share_link_created` / `share_link_revoked` | a guest link is minted / actually revoked | the user | the anchor block |
| `share_link_opened` | first guest request of a visit (after 1 h idle) | `guest` (the link id) | the anchor block |
| `data_exported` | the export zip is built | the user | — |
| `permanently_deleted` | a trashed item is hard-deleted (all deleted ids in `details`) | the caller | the root id |
| `backup_restored` | `devotion-server restore` succeeds | `system` | — |
| `audit_purged` | the retention purge removed events | `system` | — |
| `device_registered` / `device_revoked` | the owner registers / revokes a device (name, kind, actions in `details`) | the user | the device id |
| `device_paired` | a pairing code is used, or an approved request is collected (`via`: `link` / `approval`); a trusted device is a sign-in of its owner | `device` (restricted) or the owner (trusted) | the device id (restricted) |
| `app_password_created` / `app_password_revoked` | a calendar app password is minted (name only) / revoked | the user | the app password id |
| `mailbox_added` / `mailbox_removed` | a person connects a mailbox / removes it and its copied mails (no details: the mailbox id names it, never the address or the password; `docs/mailboxes.md`) | the user | the mailbox id |

Refresh-token rotations are not recorded (one every ten minutes per
open tab). Device events are not recorded yet.

Recording happens **after** the action succeeded and is best-effort: a
failed insert is logged at error level (`audit event NOT recorded`) and
does not fail the action. Every event is also emitted as a `tracing`
line with target `audit`.

## What is never stored

No passwords, no tokens, and no content: a block is referenced by id.
No key material either: a protection-key copy is named by id, level and
version, never by its salt, IV, ciphertext, KDF parameters or key id.
The viewer shows a block's title only when the reading administrator
may read that block; being an administrator of the journal grants
nothing on the content.

## Immutability

Enforced by triggers on `audit_events` (migration 017):

- `UPDATE` and `TRUNCATE` always fail;
- `DELETE` fails unless the transaction set
  `devotion.audit_purge = 'on'` and `devotion.audit_retention_days`
  to at least 90, and the row is older than that retention.

There is no HTTP route that writes, edits or deletes events. The table
has no foreign keys on purpose: a cascade from `users` or `blocks` would
be a refused delete/update and would block the parent delete. A
database superuser can still drop the triggers; that is outside what the
application can promise.

## Retention

`DEVOTION_AUDIT_RETENTION_DAYS` — unset or `0` keeps everything (the
default). Values under 90 are raised to 90. The purge runs shortly after
boot and then daily, and records an `audit_purged` event.

## Who can read it

`users.is_admin`. Migration 017 makes the oldest user an administrator,
and at every boot the oldest user is promoted if no administrator
exists (so the bootstrap user always is one). Anyone else gets **404**
on `GET /api/audit`, and the sidebar entry stays hidden.

`GET /api/audit` filters: `category` (`sign_in`, `permissions`,
`sharing`, `data`, `system`), `event`, `actor` (user id), `object`
(block id), `from` / `to` (RFC 3339, `to` exclusive), `limit` (1..=200,
default 50), `before` (cursor: the `nextBefore` of the previous page).
