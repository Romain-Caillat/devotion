# Household members

**State** : settled · 2026-09-27

**Resolves** : [The household keeps an administrator](../../rules/access/the-household-keeps-an-administrator.md)

**Solution** : A member is an account created by an invitation, and deleted with everything it opens.

**Diagram** :

```text
invitation -> passkey -> number typed -> account
```

**How** : A member is a `users` row: one instance is one household. Joining is invitation code → passkey registered on the person's own device (the code is spent then) → admin types the number and steps up → the account is created **with the id chosen at invitation time**, because it is the passkey's user handle and discoverable sign-in resolves the account by it. Never create the member under a fresh id.

Removing a member **deletes the account row** (credentials cascade: nothing left to authenticate against, no `removed_at` for every auth path to remember). Rule for what has no FK, in the same transaction: pages the member owned directly go to the **removing administrator**; grants the member made stay, `granted_by` re-pointed to that admin; share links they created are revoked. Nobody removes themselves, so an administrator always remains. See `services/household_service.rs`.

**Tickets** : [`access/word-household-events`](../../tickets/access/word-household-events.md), [`trials/try-two-devices`](../../tickets/trials/try-two-devices.md)
