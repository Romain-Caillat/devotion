# Files and images from an agent

**State** : settled · 2026-10-28

**Resolves** : [An agent sees only what was shared with it](../../rules/assistant/an-agent-sees-what-was-shared-with-it.md)

**Solution** : An agent uploads through a one-time address and names the upload, never a stored file.

**Diagram** :

```text
request_upload -> PUT -> add_files
```

**How** : 

- **Images are downloaded, never linked** (`add_images`, through `outbound_http::fetch_public`, 10 MB, image magic bytes), only onto blocks the agent owns; the address never appears in an error.
- **An agent's file comes through a one-time address, and is named by its upload id** (attach-files-from-agents, `agent_upload_service`): `request_upload` → `PUT /api/mcp/uploads/{token}` → `add_files` / `add_images`. Never accept a raw `files.id` from an agent: it could attach, then read, someone else's upload. The route is public (the token is the grant) and checks the token *before* reading the body. It sits under `/api/mcp/` because the proxies pass that prefix only.
- **`add_files` writes a body with `base`**, like any late writer, and waits for approval on a page the agent does not own; its undo removes the node by its address, wherever it was moved in the page.

**Tickets** : [`trials/try-outside-agents`](../../tickets/trials/try-outside-agents.md)
