# trials/try-a-real-model · Try the assistant with a real model

**State** : to do

**Implements** : [Model engine](../../platform/assistant/model-engine.md), [Model spending](../../platform/assistant/model-spending.md), [Questions to Devotion](../../platform/assistant/questions.md), [Assistant tasks: writing](../../platform/assistant/tasks-writing.md)

**Goal** : A model is chosen on facts, and its bill matches Devotion's count.

**Scope** :

- Add a provider and its key, ask "Which invoices are late?".
- Run `scripts/assistant-trial.sh`: notebook in photos, new categories, a page.
- Photograph an invoice, then a second one from the same issuer.
- Compare the month's count with the provider's bill, streaming and cache included (OpenRouter, then Claude).
- Add the missing test of Claude's cache write format.

**Done when** : The owner has chosen a model, and the count is within a few cents of the bill.

**Start** : Covers `intelligence/configure-models`, `answer-questions`, `cap-model-spending`, `work-in-my-space`, `cache-model-calls` and `capture/photograph-documents`.
