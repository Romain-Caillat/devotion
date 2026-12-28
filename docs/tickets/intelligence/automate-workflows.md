# intelligence/automate-workflows · Run an automation on its own

**State** : to specify

**Implements** : [Assistant tasks: writing](../../platform/assistant/tasks-writing.md)

**Goal** : A missed deadline raises an alert without anyone looking, and nothing risky happens unasked.

**Scope** :

- Declarative automations: trigger, condition, action. Reuse the steps of the action button (`action_service::run`).
- Approval matches the risk: once for filing a page, at each run for money.
- Dry run, revocation at any time, and a line in the journal for each run.

**Done when** : "Deadline passed, notify" fires on its own. A critical automation asks at each run, and revoking it stops it at once.

**Start** : Original text: [old backlog](../../archive/before-doc-kit/TICKETS.md), `automate-workflows` and `validate-by-risk`.
