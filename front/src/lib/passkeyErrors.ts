import { i18n } from '@/i18n'
import { ApiError, tooManyAttemptsMessage } from './api'
import { apiErrorMessage } from './errorMessages'
import { isPasskeyCancel } from './webauthn'

/**
 * access/sign-in-without-password — readable text for a failed passkey
 * action by a signed-in user (adding one, removing one, approving a
 * new device). `fallback` covers anything unexpected.
 * platform/translate-the-interface — the texts live in `errors.json`,
 * looked up by the server's error code.
 */
export function passkeyErrorMessage(err: unknown, fallback: string): string {
  const throttled = tooManyAttemptsMessage(err)
  if (throttled) return throttled
  if (isPasskeyCancel(err)) return i18n.t('errors:passkey.cancelled')
  const known = apiErrorMessage(err)
  if (known) return known
  // A validation refusal the interface has no text for yet: the
  // server's own (English) sentence beats a vague fallback.
  if (err instanceof ApiError && err.status === 400) return err.message
  return fallback
}
