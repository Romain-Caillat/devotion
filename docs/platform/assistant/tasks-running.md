# Assistant tasks: running and undoing

**State** : settled · 2026-10-01

**Resolves** : [Changing what exists asks first](../../rules/assistant/changing-what-exists-asks-first.md)

**Solution** : A task runs once per process, survives a restart as interrupted, and undoes by comparison.

**Diagram** :

```text
running -> waiting -> running -> done
       restart -> interrupted -> Retry
```

**How** : 

- **One run per task per process** (`runner::RUNNING`, released before the task waits); boot moves every `running` task, and every `waiting` one whose answer was claimed but not saved, to `interrupted`.
- **An answer claims the question before writing** (`claim_pending`): Approve against Decline in two tabs, only one acts. Undo claims the task too (`claim_for_undo`), so no Retry runs during it.
- **A task starts from the person's own words.** The question loop's `start_task` carries no request: the client starts the task with what the person typed, never with text the model wrote.
- **Undo compares before it restores**: a cell is put back only while it still holds what the task wrote; created blocks edited since by someone else (page history authors) are kept and named.
- **A task is its owner's**: every query takes the owner's id (404 otherwise). `messages` keeps what the tools read (redacted) for that person only; erasing a task drops its files and change log.

**Tickets** : none open
