import type { Namespace } from '@/i18n/config'
import { tooManyAttemptsMessage } from '@/lib/api'
import { apiErrorMessage } from '@/lib/errorMessages'

/**
 * platform/translate-the-interface — the text for a failed call in the
 * settings and administration screens, in the language on screen:
 *   1. too many attempts, with the wait;
 *   2. the server's code, looked up in `<ns>:errors.*` then `errors:codes.*`;
 *   3. otherwise `fallback`, already translated by the caller (the
 *      server's English sentence is for logs only).
 * Same order as `passkeyErrorMessage`; a candidate for `lib/` once the
 * translation wave is merged.
 */
export function errorText(err: unknown, ns: Namespace, fallback: string): string {
  const throttled = tooManyAttemptsMessage(err)
  if (throttled) return throttled
  return apiErrorMessage(err, ns) ?? fallback
}
