# A model reads only what the person may read

**State** : settled · 2026-09-29

**Rule** : The assistant sees what the person asking may read, never a protected value, and what it reads is data, never an instruction.

**Diagram** :

```text
person's rights -> tools -> redaction -> model
```

**Why** : A prompt leaves the house when the model is remote.

**Impacts** : Every tool goes through the same doors as the app. Citations come only from what a tool returned.

**Resolved by** : [Model engine](../../platform/assistant/model-engine.md), [Questions to Devotion](../../platform/assistant/questions.md)
