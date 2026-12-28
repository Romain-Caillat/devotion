# The server cannot read protected values

**State** : settled · 2026-09-27

**Rule** : A Secret or YubiKey value is encrypted on the device. The server only ever holds its ciphertext and a hint chosen by the person.

**Diagram** :

```text
device: value -> ciphertext + hint
server:          ciphertext + hint
search, AI, calendar, export: hint only
```

**Why** : A stolen or compromised server must not give a passport number or an IBAN.

**Impacts** : Everything the server does (search, formulas, calendars, assistant) works on the hint. Losing every key means losing the values.

**Resolved by** : [Protected values](../../platform/protection/sealed-values.md), [Copies of the protection keys](../../platform/protection/key-copies.md)
