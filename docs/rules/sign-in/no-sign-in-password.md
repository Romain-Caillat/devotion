# Nobody signs in with a password

**State** : settled · 2026-09-26

**Rule** : People sign in with a passkey (Face ID, Touch ID, a YubiKey), or are let in by a device already trusted. No sign-in password exists.

**Diagram** :

```text
Passkey ------------------------> signed in
New device -> trusted device --> signed in
```

**Why** : A password is guessed, stolen or forgotten, and throttling it lets a stranger lock the owner out.

**Impacts** : Passkeys are bound to the server's address: changing it means registering them again. The last resort is a one-time link made on the server.

**Resolved by** : [Sign-in doors](../../platform/sign-in/sign-in-doors.md), [Sign-in from the installed app](../../platform/sign-in/installed-app.md)
