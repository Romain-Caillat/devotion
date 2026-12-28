# Raising and lowering a protection

**State** : settled · 2026-09-27

**Resolves** : [Lowering a protection takes more than raising it](../../rules/protection/lowering-takes-more-than-raising.md)

**Solution** : Raising erases the readable copies. Lowering takes the owner, a gesture and a journal line.

**Diagram** :

```text
raise -> encrypt -> erase history and trash
lower -> owner + gesture -> decrypt on device
```

**How** : 

- A cell turning protected erases its clear values from history in the same transaction; raising a column erases the trash's too. Backups keep them until they expire.
- **Lowering a column takes more than raising it.** To ordinary, or YubiKey to Secret: owner of the database, a fresh step-up for `LowerProtection`, decided under the collection lock (`collection_service::lowers`), journaled. Raising stays at write.
- **Protecting an attached file erases the readable copy, so it is narrow** (`file_protection_service`): owner of the page only (keys are per person: an editor would lock the owner out for good); the erasure rewrites only trash, revisions and stored live documents of blocks the caller owns, and captures that are theirs or filed into the page (`FILE_KEPT_ELSEWHERE`), since the caller writes the body that cites the file; every open room is saved before the check and before the transaction; a failure after the live swap puts the replaced node back (`undo_live_swaps`). Only media nodes become the protected node; a link is unwrapped. The client downloads the readable file `no-store`.
- Erasing a capture erases only the examples made from it (`document_examples.capture_id`, migration 046); a row with no capture id falls back to the old person-and-summary match.
- **"Make ordinary" never goes through the offline queue**: queued, the decrypted value would wait in the vault and, refused at replay, be kept there as a version to recover. Offline or with a write pending on the entry, it is refused before the gesture.

**Tickets** : [`trials/try-protected-values`](../../tickets/trials/try-protected-values.md)
