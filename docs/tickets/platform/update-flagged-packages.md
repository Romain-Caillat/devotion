# platform/update-flagged-packages · Update the two packages with a known flaw

**State** : blocked · waiting for new versions

**Implements** : to define with the specification

**Goal** : The list of accepted vulnerabilities is empty.

**Scope** :

- `curve25519-dalek`, through `age`, which seals the backups. Devotion uses a passphrase, not the affected keys.
- `libsqlite3-sys`, in the installed app's vault. Its version is tied to sqlx 0.8.

**Done when** : `cargo audit` passes with no exception but `rsa`, which is never compiled.

**Start** : Reasons and identifiers: `.cargo/audit.toml`. The weekly check stays green meanwhile.
