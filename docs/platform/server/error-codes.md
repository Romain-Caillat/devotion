# Error codes

**State** : settled · 2026-09-10

**Resolves** : [Every word on screen is translated](../../rules/interface/every-word-is-translated.md)

**Solution** : Refusals carry a code and its values. The screen writes the sentence.

**Diagram** :

```text
AppError::refused(code) -> details.params -> t()
```

**How** : 

- **Error codes:** structured string codes on the wire (`VALIDATION_ERROR_*`, `INSUFFICIENT_ROLE_TO_GRANT`). One variant covers a family; do not mint an HTTP-status-specific code when an existing family fits. A new refusal that reaches a screen uses `AppError::refused(code, message).with(key, value)`: the values go out as `details.params` (GraphQL: `params`) and fill the translated text. Beware: `error::classify_validation` matches on message needles — the arm order is load-bearing and fragile; do not add needles when `refused` fits. A caller that turns a refusal into something else must match `Refused` too (`AppError::as_refusal`): matching `ValidationError(_)` alone silently misses coded ones. Failures stored as data (import problems, backup status, external calendar) carry `code` + `params` too; screens read them with `codeText`.

**Tickets** : none open
