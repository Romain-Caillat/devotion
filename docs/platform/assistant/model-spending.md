# Model spending

**State** : settled · 2026-10-01

**Resolves** : [Paid calls stop at the household's cap](../../rules/assistant/paid-calls-stop-at-the-cap.md)

**Solution** : The engine counts each call in micro-euros and checks the cap before the next one.

**Diagram** :

```text
usage x price -> month's total -> cap
```

**How** : (intelligence/cap-model-spending, `back/src/services/llm/spending.rs`.)

**Only `ModelSession` counts and refuses.** `open` refuses an unpriced remote model (`LLM_MODEL_UNPRICED`) and a paid one at the cap; `stream` checks the cap again before *every* call (a task stops at its next round) and records the call's usage before yielding its last item. A feature that calls a provider directly escapes the cap.

**`ChatEvent::Usage` never leaves the engine.** Providers report running totals; the guard folds them (`Usage::merge`) and swallows them. A stream dropped mid-answer still records what it got (the meter's `Drop` spawns the insert).

**Free means `egress == local`**, the effective label. Overriding the label of a home model to a name makes it paid (it then needs a price).

**Amounts are integer micro-euros** (a price per million tokens is micro-euros per token), rounded up per call. Never floats in sums.

**`Usage::input_tokens` is all billed input, cache included**; the cache read and write parts are subsets (intelligence/cache-model-calls). The two wire formats differ: the standard format's `prompt_tokens` already includes `cached_tokens`, Anthropic's `input_tokens` does not include `cache_read_input_tokens` / `cache_creation_input_tokens` (the parser sums them). An unpriced cache read costs the input price, an unpriced cache write 1.25 × input: never cheaper than the bill.

**The cap is soft by the calls in flight**: checked before, counted after. Concurrent calls may pass it by their own cost; nothing more.

`llm_usage.user_id` is SET NULL when a member is removed and `provider_id` has no FK: removing someone or a provider must not lower the month.

**Tickets** : [`trials/try-a-real-model`](../../tickets/trials/try-a-real-model.md)
