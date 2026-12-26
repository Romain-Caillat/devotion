# access/word-household-events · Word the household events in the audit log

**State** : to do

**Implements** : [Household members](../../platform/access/household-members.md)

**Goal** : The six `member_*` events read as sentences in the audit log.

**Scope** :

- Add `member_invited`, `member_invitation_revoked`, `member_join_requested`, `member_approved`, `member_join_denied` and `member_removed` to `front/src/features/audit/describe.ts`.
- Word them in French and in English.

**Done when** : Inviting, approving and removing a member each leave a readable line in both languages.

**Start** : Left over from `access/manage-household`. The six events were checked as missing on 26 December 2026.
