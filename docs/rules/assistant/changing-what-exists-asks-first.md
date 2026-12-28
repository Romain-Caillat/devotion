# Changing what exists asks first

**State** : settled · 2026-10-01

**Rule** : The assistant and agents create freely, ask before changing what they did not make, never delete, and everything they did can be undone.

**Diagram** :

```text
create            -> done
batch or doubt    -> review table
change existing   -> Approve / Decline
```

**Why** : A page that says "change this" must not be obeyed.

**Impacts** : The rule lives in code. A tool that bypasses it also bypasses the journal and undo.

**Resolved by** : [Assistant tasks: writing](../../platform/assistant/tasks-writing.md), [Assistant tasks: running and undoing](../../platform/assistant/tasks-running.md), [What an agent writes](../../platform/agents/agent-tasks.md)
