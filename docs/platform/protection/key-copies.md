# Copies of the protection keys

**State** : settled · 2026-09-27

**Resolves** : [The server cannot read protected values](../../rules/protection/the-server-cannot-read-protected-values.md)

**Solution** : Each level's key is wrapped once per passkey and once for the recovery card.

**Diagram** :

```text
level key -> copy per passkey
          -> copy for the card
```

**How** : 

- A passkey copy is bound to the passkey that signed the `manage_keys` step-up, never to an id in the body. The last copy of a level's newest key is never deleted, directly or through its passkey.
- Two copies in one batch never share a salt: one PRF output must not derive both levels' KEKs. One card at a time: a new card copy replaces the old one in the same transaction.
- Re-wrapping opens the raw key inside the flow and wipes it in `finally` (`lib/crypto/enrol.ts`); never make the session's keys extractable to "save a gesture", and never hold raw keys or card words in storage.
- **The key-copy journal carries no key material.** `key_copies_added`, `key_copy_removed`, `recovery_card_replaced` hold which passkey, level and version only (`key_service::added_details`); never a salt, IV, ciphertext, KDF or key id. Same for `column_protection_lowered` (column, from, to, confirming passkey): never a value.
- **"YubiKey only" is the browser's word, not a proof.** A YubiKey copy (`NOT_A_SECURITY_KEY`), and lowering a YubiKey column (`PROTECTION_LOWER_NEEDS_YUBIKEY`), are refused when the signer's registration reported a platform authenticator, `internal`/`hybrid` transports or the BE flag (`Connection::not_a_security_key`); a passkey with nothing recorded (before migration 044) passes. It stops an honest mistake (a phone by QR code answers `cross-platform`), not a hostile client. Every registration path must store the connection (`Connection::reported`): one that does not makes the check pass in silence.

Reference: [zero-knowledge-recovery.md](../../zero-knowledge-recovery.md).

**Tickets** : [`access/enforce-encryption-tiers`](../../tickets/access/enforce-encryption-tiers.md), [`trials/try-protected-values`](../../tickets/trials/try-protected-values.md)
