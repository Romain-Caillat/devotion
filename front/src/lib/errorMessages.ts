import { i18n } from '@/i18n'
import type { Namespace } from '@/i18n/config'
import { ApiError } from './api'

const CODE_LIKE = /^[A-Z][A-Z0-9_]+$/

/**
 * platform/translate-the-interface — the text for a server error code,
 * in the language on screen, or null when no text is known.
 *
 * The server answers with stable codes (`LAST_PASSKEY`,
 * `VALIDATION_ERROR_*`) and an English message for logs. The interface
 * shows a translated text looked up by code:
 *   1. `<ns>:errors.<CODE>` — the screen's own wording, when `ns` is given;
 *   2. `errors:codes.<CODE>` — the shared wording.
 * Some routes still put the code in the message (`PASSKEYS_UNAVAILABLE`);
 * a message shaped like a code is looked up the same way. The server's
 * English message is never returned from here: callers fall back to
 * their own translated text.
 */
export function apiErrorMessage(err: unknown, ns?: Namespace): string | null {
  if (!(err instanceof ApiError)) return null
  for (const code of [err.code, err.message]) {
    const text = codeText(code, err.params, ns)
    if (text) return text
  }
  return null
}

/**
 * polish-errors-lang — the text of a server code, filled with its
 * values (`params`), or null when no text is known. Same lookup as
 * `apiErrorMessage`, for codes that do not come as an error: an import
 * problem, the last backup failure, an external calendar's last
 * failure. A `reasonCode` param (a problem caused by another refusal)
 * is turned into that refusal's text, as `reason`.
 */
export function codeText(
  code: string | null | undefined,
  params?: Record<string, unknown> | null,
  ns?: Namespace,
): string | null {
  if (!code || !CODE_LIKE.test(code)) return null
  const t = i18n.t as unknown as (key: string, values?: Record<string, unknown>) => string
  const { reasonCode, ...values } = params ?? {}
  // `<key>_withReason` says the same with the cause, when it is known.
  const reason = typeof reasonCode === 'string' ? codeText(reasonCode, values, ns) : null
  if (reason) values.reason = reason
  const keys = [...(ns ? [`${ns}:errors.${code}`] : []), `errors:codes.${code}`]
  for (const key of keys) {
    if (reason && i18n.exists(`${key}_withReason`, values)) return t(`${key}_withReason`, values)
    if (i18n.exists(key, values)) return t(key, values)
  }
  return null
}

/**
 * The text to show for a failed request: the translated text for its
 * code when one is known; else, for a validation refusal the interface
 * has no text for yet, the server's own sentence (it names the reason,
 * such as a size limit or a page that cannot be copied); else
 * `fallback`, already translated by the caller.
 */
export function apiErrorText(err: unknown, fallback: string, ns?: Namespace): string {
  const known = apiErrorMessage(err, ns)
  if (known) return known
  if (err instanceof ApiError && err.code.startsWith('VALIDATION_ERROR') && err.message) {
    return err.message
  }
  return fallback
}
