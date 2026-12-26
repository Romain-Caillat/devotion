# plugins/detect-conflicts · Find plugin conflicts at install time

**State** : blocked · only if a plugin runs inside Devotion

**Implements** : [Plugin calls](../../platform/plugins/plugin-calls.md)

**Goal** : Two plugins claiming the same thing are found before use.

**Scope** :

- Conflicts and missing dependencies are reported.
- A plugin may add tags. A new data type stays a change of the core.

**Done when** : To write with the specification.

**Start** : Plugins are separate services since 25 December 2026. `epics.md`, epic 11 (FR74, FR75). Original text: [old backlog](../../archive/before-doc-kit/TICKETS.md), same name.
