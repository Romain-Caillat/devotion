import { ApiError, tooManyAttemptsMessage } from './api'
import { isPasskeyCancel } from './webauthn'

/**
 * access/sign-in-without-password — readable text for a failed passkey
 * action by a signed-in user (adding one, removing one, approving a
 * new device). `fallback` covers anything unexpected.
 */
export function passkeyErrorMessage(err: unknown, fallback: string): string {
  const throttled = tooManyAttemptsMessage(err)
  if (throttled) return throttled
  if (isPasskeyCancel(err)) return 'The passkey check was cancelled. Nothing changed.'
  if (err instanceof ApiError) {
    switch (err.code) {
      case 'LAST_PASSKEY':
        return 'This is your only way to sign in. Add another passkey before removing this one.'
      case 'PASSKEY_REQUIRED':
        return 'Add a passkey to your account first (Passkeys, in the sidebar).'
      case 'STEP_UP_FAILED':
      case 'STEP_UP_REQUIRED':
        return 'The passkey check did not pass. Nothing changed; try again.'
      case 'INVALID_PASSKEY':
        return 'The new passkey was not accepted. Try again.'
    }
    if (err.message === 'PASSKEYS_UNAVAILABLE') {
      return 'This server cannot use passkeys yet (see docs/passkeys.md).'
    }
    if (err.status === 400) return err.message
  }
  return fallback
}
