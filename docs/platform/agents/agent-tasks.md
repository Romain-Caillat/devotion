# What an agent writes

**State** : settled · 2026-10-28

**Resolves** : [Changing what exists asks first](../../rules/assistant/changing-what-exists-asks-first.md)

**Solution** : An agent writes inside its own task, with the assistant's risk rule.

**Diagram** :

```text
first write -> opens a task -> 30 min idle -> closed
```

**How** : 

- **An agent writes only inside an agent task** (`driver = 'agent'`), never inside a task of the household's model (404). Only the person answers a review or an approval, in the Tasks screen; `decide` does not spawn the runner for an agent task, the agent reads the outcome.
- **No loop runs for an agent task.** It stays `running` between calls: `interrupt_running` skips it, `retry` refuses it (it would start Devotion's model on it). Each call takes the task's run slot (`runner::hold`), so calls never interleave and undo/erase wait.
- **Implicit tasks** (let-agents-continue-their-work): a write without `taskId` goes into the agent's running task (same token), opened on the first write; tasks idle 30 min are closed `done` on the next call.
- **What a person's agents made stays theirs** until someone else's hand: `store::agent_owned` = created in an agent task of the same person, and `blocks.updated_at` ≤ the last agent change + 10 s (changes are recorded *before* the write). Agent-only: Devotion's own assistant keeps "this task's creations". `blocks.updated_at` is set by the store, so tests age the change log instead.
- **Risk rule, new databases** (deposit-a-reflection): entries into a database the task (or an agent of the person) created are written at once; doubtful rows are ticked in a boolean "À vérifier" / "To check" column, never stored as a guess. Elsewhere the review stays.

**Tickets** : [`intelligence/let-agents-continue-their-work`](../../tickets/intelligence/let-agents-continue-their-work.md)
