# intelligence/automate-workflows · Run an automation on its own

**State** : to specify

**Implements** : to define with the specification

**Goal** : A missed deadline raises an alert without anyone looking.

**Scope** :

- Declarative automations: trigger, condition, action.
- Reuse the steps of the action button (`action_service::run`): a trigger brings its own "here".
- Every run is journaled.

**Done when** : An automation "deadline passed, notify" fires on its own.

**Start** : `epics.md`, story 8.3. Step model: [action button ticket](../../archive/tickets/editor/run-action-buttons.md). Original text: [old backlog](../../archive/before-doc-kit/TICKETS.md), same name.
