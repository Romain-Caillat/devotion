import type { Namespace } from '@/i18n/config'
import { ApiError, tooManyAttemptsMessage } from '@/lib/api'
import { apiErrorMessage } from '@/lib/errorMessages'

/**
 * platform/translate-the-interface — the text for a failed call in the
 * settings and administration screens, in the language on screen:
 *   1. too many attempts, with the wait;
 *   2. the server's code, looked up in `<ns>:errors.*` then `errors:codes.*`;
 *   3. a validation refusal (400) the interface has no text for yet: the
 *      server's own English sentence beats a vague fallback;
 *   4. otherwise `fallback`, already translated by the caller.
 * Same order as `passkeyErrorMessage`; a candidate for `lib/` once the
 * translation wave is merged.
 */
export function errorText(err: unknown, ns: Namespace, fallback: string): string {
  const throttled = tooManyAttemptsMessage(err)
  if (throttled) return throttled
  const known = apiErrorMessage(err, ns)
  if (known) return known
  if (err instanceof ApiError && err.status === 400 && err.message) return err.message
  return fallback
}
