# access/enforce-encryption-tiers · Open protected values with each device's own biometrics

**State** : in progress

**Implements** : [Protected values](../../platform/protection/sealed-values.md), [Copies of the protection keys](../../platform/protection/key-copies.md)

**Goal** : A protected value opens in the installed app with Face ID or Touch ID, and on an iPhone with a YubiKey.

**Scope** :

- Keep a copy of the Secret key behind the device's own biometrics (Secure Enclave, Keystore).
- Hand that key to a new device when it is approved.
- Read a YubiKey on the iPhone (NFC or Lightning), in the installed app.
- Settle what happens when a household member protects a value with their own keys: the owner can no longer read it.
- Clear a picture or PDF preview shown before the file was protected from the device's cache.

**Done when** : On a new device approved by its owner, a Secret value opens with that device's biometrics alone.

**Start** : Everything else is delivered: see the [original ticket](../../archive/tickets/access/enforce-encryption-tiers.md). Native code in `src-tauri/`.
