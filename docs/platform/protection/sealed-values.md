# Protected values

**State** : settled · 2026-09-27

**Resolves** : [The server cannot read protected values](../../rules/protection/the-server-cannot-read-protected-values.md)

**Solution** : The server stores envelopes it cannot open, and every reader of cells goes through one function that yields the hint.

**Diagram** :

```text
{v, level, alg, kv, iv, ct, preview?}
cleartext(cell) -> preview
```

**How** : (access/enforce-encryption-tiers; design in `docs/security-model.md`, technical appendix.) The server holds no level key and nothing that derives one: only wrapped copies (`wrapped_keys`), envelopes (`{v, level, alg, kv, iv, ct, preview?}` in `values`) and encrypted file bytes. Three rules follow, each silent when broken:

- **Ciphertext is opaque.** Any new server path that reads a cell as data (index, filter, sort, formula, DAV, CSV, AI) goes through `protected_value::cleartext` and sees the preview only. `->>` on an envelope returns the whole object, ciphertext included.
- **The preview is the only clear part.** Never add a clear field to the envelope; the validator refuses unknown keys on purpose.
- **Keyless callers never get ciphertext.** Restricted devices and guest links get the redacted shape through `hide_unreadable_relations` (the one chokepoint every entry response passes); a new route returning entries must pass there too. No signed URL for an encrypted file.
- A path that writes a cell back from a reader that only saw the preview (CardDAV) must skip protected cells, or it overwrites the ciphertext. Client side too: views place a protected cell by its hint (`lib/crypto/protect.ts::cellClearValue`), and a drag or reschedule of a protected date is ignored, since it would write the date in clear.
- A protected attachment's page node keeps the hint as `name` and the public header as `encryption`; the real name lives only inside the ciphertext. The page body is ordinary data.

Reference: [security-model.md](../../security-model.md).

**Tickets** : [`access/enforce-encryption-tiers`](../../tickets/access/enforce-encryption-tiers.md), [`access/encrypt-whole-pages`](../../tickets/access/encrypt-whole-pages.md), [`trials/try-protected-values`](../../tickets/trials/try-protected-values.md)
