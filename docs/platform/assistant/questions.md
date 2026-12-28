# Questions to Devotion

**State** : settled · 2026-10-07

**Resolves** : [A model reads only what the person may read](../../rules/assistant/a-model-reads-as-the-person.md)

**Solution** : A loop of read-only tools running as the person asking.

**Diagram** :

```text
question -> tool -> ... -> answer + citations
```

**How** : (intelligence/answer-questions, `back/src/services/questions/`.) Each rule is silent when broken:

- **Every tool reads through the REST chokepoints for the asker** (`semantic_index_service::answer`, `readable_collections`, read role then `list_filtered_entries`, linked-view gate then role then `hide_unreadable_relations_one`), and every value goes through `llm::redact`. A signed-in user holds keys, so `hide_unreadable_relations` leaves envelopes in place: `redact` is the only thing keeping ciphertext out of a prompt. Unreadable answers `tools::NOT_FOUND`, byte-identical to missing.
- **Only ids a tool returned during the question become citations.** An id the model writes is never looked up: resolving it would hand out the title of a block the asker cannot read.
- **A pinned question stores the question only** (`question` widget, `{question}`). A dashboard is shared; an answer is its reader's: never in the layout, never on the server. Since intelligence/cache-model-calls (owner's go, 7 Oct 2026) a finished answer is also kept in the reader's own sealed vault (`features/dashboard/keptAnswers.ts`), so opening the app again does not pay the model again; the first display of a new day, or Refresh, asks again. It goes in `meta` (a read-cache store, wiped at sign-out), never in `queries` (the catch-up replays every record there), under a hashed id, and carries `blockIds` (cited blocks and their databases) so the store's chokepoint refuses it, and `purgeNever` drops it, when one is "never". The ids come from the server's `sources` frame (every block a tool returned, cited or not, and its database; sent before `done`), not only the citations: an entry read but not cited must count too. Never in a wall's vault; without a vault, the tab's memory only.
- **One loop, one `done`.** The SSE of a question frames several model rounds; only the very last frame is `done`/`error` (the client reader stops at the first). The last round is sent without tools.
- **Automatic tags exist twice**: `semantic_index_service::auto_tags` at column creation, and migration 042 (one-time backfill). A tag someone removes stays removed; never re-run the rule at startup.

**Tickets** : [`intelligence/answer-questions`](../../tickets/intelligence/answer-questions.md), [`trials/try-a-real-model`](../../tickets/trials/try-a-real-model.md)
