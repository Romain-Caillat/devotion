# intelligence/answer-questions · Decide which dates enter the global calendar

**State** : blocked · owner's decision

**Implements** : [Questions to Devotion](../../platform/assistant/questions.md), [Semantic index lock order](../../platform/server/semantic-index.md)

**Goal** : The global calendar shows the dates that matter, not every date column.

**Scope** :

- Every date column now carries a semantic tag, a date of birth included.
- Decide: all of them, only some, or a choice per database.

**Done when** : To write once the owner has decided.

**Start** : The rest is delivered: see the [original ticket](../../archive/tickets/intelligence/answer-questions.md). The rule is `semantic_index_service::auto_tags`.
