# Lowering a protection takes more than raising it

**State** : settled · 2026-09-27

**Rule** : Making a protected column or file readable again takes its owner and a fresh passkey gesture, and is journaled.

**Diagram** :

```text
ordinary -> Secret -> YubiKey : editor
YubiKey -> Secret -> ordinary : owner + gesture
```

**Why** : A stolen session must not be able to expose what was protected.

**Impacts** : Raising stays open to editors, who encrypt with their own keys: the owner may then be unable to read the value.

**Resolved by** : [Raising and lowering a protection](../../platform/protection/raising-and-lowering.md)
