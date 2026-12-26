# Sign-in doors

**State** : settled · 2026-09-26

**Resolves** : [Nobody signs in with a password](../../rules/sign-in/no-sign-in-password.md)

**Solution** : The doors reveal nothing about accounts, and a new device's number is typed, never shown to the approver.

**Diagram** :

```text
new device: 4821 -> person -> trusted device: type 4821
```

**How** : Passkey sign-in names no account (the authenticator says whose credential it is). Asking a trusted device answers an unknown email exactly like a known one, with a request that can never be approved.

*The approver types the new device's number*

The approving device never receives the new device's number: it types it to get the step-up challenge (four digits, three misses per request, counted under the row lock). Sending it back would make typing theatre.

Reference: [passkeys.md](../../passkeys.md).

**Tickets** : [`trials/try-two-devices`](../../tickets/trials/try-two-devices.md)
