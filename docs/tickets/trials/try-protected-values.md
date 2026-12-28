# trials/try-protected-values · Try protected values with real keys

**State** : to do

**Implements** : [Protected values](../../platform/protection/sealed-values.md), [Copies of the protection keys](../../platform/protection/key-copies.md), [Raising and lowering a protection](../../platform/protection/raising-and-lowering.md)

**Goal** : Protection works with a real Face ID, Touch ID and YubiKey.

**Scope** :

- Turn protection on, protect a value and a file, show, copy, make ordinary.
- Print the recovery card from the Mac app and open a value with it.
- Register a spare YubiKey, and check that one touch gives both keys.
- Safari: copying right after the passkey prompt.
- Open a YubiKey value from the browser in the Mac app.

**Done when** : Each gesture works on the owner's devices, or has its own ticket.

**Start** : No passkey gesture was ever made for real: tests simulate it. Covers `access/enforce-encryption-tiers` and `access/protect-values-and-show-rights`.
