# Interface text

**State** : settled · 2026-09-10

**Resolves** : [Every word on screen is translated](../../rules/interface/every-word-is-translated.md)

**Solution** : Every string is a typed key with a French and an English version.

**Diagram** :

```text
t("zone:screen.element")
```

**How** : 

- **No UI text in code.** Every word a person reads (labels, aria labels, placeholders, toasts, errors) comes from `t()` with a key in both `front/src/i18n/locales/fr/<ns>.json` and `en/<ns>.json`; French is the typed reference, a parity test guards English. Keys are `ns:componentOrScreen.element`; one namespace per zone; `common` for shared verbs. Plurals use `_one`/`_other`, plus `_many` in French (without it i18next prints the raw key for large counts). Whole sentences with `{{vars}}`, never concatenation. Dates, numbers and money only through `lib/format.ts` (no `Intl`/`toLocale*`/`'fr-FR'`/ `date-fns/locale` in features). Server errors are shown by code via `apiErrorMessage(err, ns)`; the server's English message is logs-only. Tests run in English. The language choice is stored on the account (`users.language`, `PUT /api/me/language`) and applied when the account arrives at sign-in; the device choice (localStorage) is the fallback before sign-in and keeps the last account language.

**Tickets** : none open
