# Model engine

**State** : settled · 2026-09-29

**Resolves** : [A model reads only what the person may read](../../rules/assistant/a-model-reads-as-the-person.md)

**Solution** : One engine for every provider, with sealed keys and redacted prompts.

**Diagram** :

```text
feature -> redact -> ModelSession -> provider
```

**How** : (intelligence/configure-models, `back/src/services/llm/`.) Each rule is silent when broken:

**Provider API keys are sealed with AES-256-GCM under HKDF(`DEVOTION_TOKEN_HMAC_KEY`)**, the provider id as associated data (`llm::secret`). Never under the per-process fallback key: a restart would make every key unreadable. Without a configured HMAC key the server refuses to store a key (`LLM_SERVER_SECRET_MISSING`); backups carry the HMAC key, so a restore opens them again. A key is never returned: `apiKeyLast4` only.

**Every prompt built from block data goes through `llm::redact`** (protected values as their preview or nothing). Permission filtering is NOT done there: the caller passes only what the asking person can read, through the same chokepoints as REST.

**Every model call goes through `ModelSession::stream`**, which journals `model_called` (who, model, egress; never content) and applies the timeouts. A feature that calls a provider client directly skips both.

**Provider addresses may be private on purpose** (Ollama on the LAN): the SSRF guard of `outbound_http` does not apply, but redirects are never followed (the key would ride along) and environment proxies are ignored.

The egress label is derived from the literal host (no DNS) and stored only when the owner overrides it, so a new address re-derives it.

**A document is confirmed by its capture id, never a file id** (capture/photograph-documents, `document_service`): `block_file_urls` signs every upload an entry points at, so a confirm taking a raw file id would let anyone attach, then download, someone else's upload. Only writable databases are offered to the model, never a protected, computed, link or file column; correction examples are stored redacted.

`FakeProvider` exists only under the `fake-llm` feature, enabled by the crate's self dev-dependency; `cargo tree -e normal` must never show it.

**Tickets** : [`capture/photograph-documents`](../../tickets/capture/photograph-documents.md), [`trials/try-a-real-model`](../../tickets/trials/try-a-real-model.md), [`capture/turn-mail-into-entry`](../../tickets/capture/turn-mail-into-entry.md)
