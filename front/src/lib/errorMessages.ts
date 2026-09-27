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
  const t = i18n.t as unknown as (key: string) => string
  for (const code of [err.code, err.message]) {
    if (!code || !CODE_LIKE.test(code)) continue
    if (ns && i18n.exists(`${ns}:errors.${code}`)) return t(`${ns}:errors.${code}`)
    if (i18n.exists(`errors:codes.${code}`)) return t(`errors:codes.${code}`)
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
