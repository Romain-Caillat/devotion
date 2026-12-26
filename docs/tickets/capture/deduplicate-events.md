# capture/deduplicate-events · Keep one event for one invoice

**State** : to specify

**Implements** : to define with the specification

**Goal** : An invoice received by photo, mail and bank feed stays one event.

**Scope** :

- Match by fixed rules: issuer, amount, date range.
- Merge alone when it is clear, ask otherwise.
- One source is authoritative per property. Linked entities become relations.

**Done when** : The same document captured twice gives one event carrying both sources.

**Start** : `epics.md`, story 7.4. Original text: [old backlog](../../archive/before-doc-kit/TICKETS.md), same name.
