# Assistant tasks: writing

**State** : settled · 2026-10-01

**Resolves** : [Changing what exists asks first](../../rules/assistant/changing-what-exists-asks-first.md)

**Solution** : Every write goes through one module that applies the risk rule and records the change first.

**Diagram** :

```text
record_change -> write under a derived id
```

**How** : (intelligence/work-in-my-space, `back/src/services/assistant/`.) Each rule is silent when broken:

- **Every write tool goes through `actions`**: Editor on the target with the linked-view gate first (refusals read like `tools::NOT_FOUND`), never a deletion, never a protected or computed column. Reads reuse `questions::tools`, so they stay redacted and as the asker.
- **The risk rule lives in code, never in the prompt.** Creating runs alone; a batch or a doubtful value returns `Pending::Review`; changing what the task did not create returns `Pending::Validation`. A page saying "change this" can only make the model *ask*. A new write tool must pick its rule here.
- **Record, then write, under derived ids.** `record_change` (ON CONFLICT DO NOTHING, keyed by the model's call) runs *before* the write, and created blocks take `derived_id(task, call)`: a call run again after a restart finds its block (`*_as` replay) and keeps the first `before`. A write tool that skips either duplicates on Retry or undoes to the wrong value.
- **A date is never guessed**: only a full ISO day is stored (`actions::iso_date`); anything else is flagged and left empty until the person types it. The reviewed rows are checked again server-side.
- **A call's key is the server's, never the provider's.** Each saved call is renamed `r<round>c<index>_<provider id>` (`runner::call_key`): the key feeds the change log and the risk rule, and a server that omits or reuses ids would otherwise let a change skip its approval.

**Tickets** : [`trials/try-a-real-model`](../../tickets/trials/try-a-real-model.md), [`intelligence/automate-workflows`](../../tickets/intelligence/automate-workflows.md)
