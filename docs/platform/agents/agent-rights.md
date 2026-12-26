# What an agent sees

**State** : settled · 2026-10-28

**Resolves** : [An agent sees only what was shared with it](../../rules/assistant/an-agent-sees-what-was-shared-with-it.md)

**Solution** : The agent is a subject of the permission graph, checked together with its person.

**Diagram** :

```text
ensure_can_read = person AND agent
```

**How** : 

- **An agent sees only what was shared with it** (share-with-agents, `permission_service`). A token sets `CallerIdentity.agent` to the person's agent subject (`agent_subject_id`: UUID v5 under the user id, `local` for `dva_…` tokens, `mobile` for OAuth grants), and `ensure_can_read` / `ensure_role` / `ensure_can_write` require the person's relation **and** that subject's (`agent_allows`). A path that calls `graph.can_access(caller.subject_id, …)` directly skips the agent half: everything reachable from `/api/mcp` must go through the `ensure_*` gates. An agent tuple grants nothing alone (agent ids never equal a user id). What an agent creates is shared with it (`share_with_agent`) **right after creation, before any other write on it**, or its own next step is refused. A person shares with their own agent without being Admin, never above their own role nor Editor; someone else's agent is never a target.
- **No preview of a protected value for an agent**: `api::mcp` runs each call inside `redact::without_previews` (a task-local). A write path that spawns a task loses the flag and would send previews again.
- **Agent activity** (show-agent-activity): reads are journaled in `api::mcp` from the read tool's *result* (`id` / `…Id` keys holding a UUID), so a read tool whose result names blocks under another key is invisible to the panel. One change undone alone gets `undone_at`; "Undo everything" skips those, and `undo_change` takes the task's run slot like an agent call.

**Tickets** : [`intelligence/share-with-agents`](../../tickets/intelligence/share-with-agents.md), [`trials/try-outside-agents`](../../tickets/trials/try-outside-agents.md)
