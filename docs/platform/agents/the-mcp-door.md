# The agents' door

**State** : settled · 2026-10-28

**Resolves** : [An agent sees only what was shared with it](../../rules/assistant/an-agent-sees-what-was-shared-with-it.md), [Everything is closed unless opened](../../rules/access/closed-by-default.md)

**Solution** : One public route with its own tokens, which opens nothing else.

**Diagram** :

```text
agent token -> /api/mcp only
session     -> everything but /api/mcp
```

**How** : (intelligence/open-to-external-agents, `api/mcp.rs`, `services/assistant/agent.rs`.) Each rule is silent when broken:

- **No second set of tools.** `/api/mcp` lists `questions::tools::specs()` and `actions::specs()` (plus `start_task`, `task_status`, `finish_task`) and runs them through `Tools::run` / `actions::run`. A tool added to the assistant reaches agents with it; a write tool that bypasses `actions` bypasses the risk rule, the change log and undo.
- **Token spaces never cross.** `/api/mcp` takes an agent token (`dva_…`) and nothing else; an agent token opens nothing else (the middleware, before the session path). So a leaked token cannot mint its successor or reach REST. Agent tokens always expire (≤ 365 days).
- The MCP transport is stateless (one JSON answer per POST) and checks `Host` (`DEVOTION_MCP_ALLOWED_HOSTS`, else loopback and the frontend hosts): a public address the front is not served from must be listed.
- **A connector's grant is an agent token row** (connect-claude-everywhere, `oauth_service.rs`): OAuth refresh rotates both hashes on the *same* row, so `AgentAuth.token_id` and the tasks it drives survive renewal. A new row per refresh would orphan the agent's open task. Refresh tokens (`dvr_…`) never open `/api/mcp`.
- **Only the MCP door is public** (owner decision 2026-11-24, opened 2026-11-28): PCT 100's `devotion-mcp` router passes `/api/mcp`, `/api/oauth/register|token` and `/.well-known/oauth-*` to Caddy's `:8480` site on LXC 104 (published on the LAN address only, 403 to any source but PCT 100); the consent page and the rest stay on NetBird. In a Caddyfile, `handle` runs before `respond` unless both sit in a `route`: the first `:8480` site's address guard never applied. No allow list on Anthropic's addresses (the Freebox rewrites sources).

**Tickets** : [`intelligence/guide-agents-to-devotion`](../../tickets/intelligence/guide-agents-to-devotion.md), [`trials/try-outside-agents`](../../tickets/trials/try-outside-agents.md)
