# intelligence/let-agents-continue-their-work · Let an agent rewrite and remove its own creations

**State** : blocked · owner's decision

**Implements** : [What an agent writes](../../platform/agents/agent-tasks.md)

**Goal** : "Move the museum to tomorrow and drop the cruise" applies at once to a programme the agent wrote.

**Scope** :

- `update_page`: append, replace a section, rewrite.
- Move and remove what the agent created, with undo.
- This reverses "never delete" and "no page rewrite" (28 October 2026), for the agent's own creations only.

**Done when** : In a new conversation on another device, the request applies without approval. The same request on an entry the person edited arrives as a proposal.

**Start** : Editing its own entries is delivered: see the [original ticket](../../archive/tickets/intelligence/let-agents-continue-their-work.md).
