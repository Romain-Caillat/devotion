# The household keeps an administrator

**State** : settled · 2026-09-27

**Rule** : Only an administrator adds or removes a member, nobody removes themselves, and a removed member loses every access at once.

**Diagram** :

```text
remove member -> account, sessions, devices, passkeys gone
              -> their pages go to the administrator
```

**Why** : A household without an administrator could not be repaired from the app.

**Impacts** : Pages outlive the person: they move to the administrator who removed them.

**Resolved by** : [Household members](../../platform/access/household-members.md)
