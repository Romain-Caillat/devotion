import { ApiError } from '@/lib/api'
import { apiErrorMessage } from '@/lib/errorMessages'

/**
 * platform/translate-the-interface — the text shown when a database
 * call fails, in the language on screen:
 *   1. the translated text of the server's error code
 *      (`database:errors.<CODE>`, then `errors:codes.<CODE>`);
 *   2. last resort, the server's own sentence for a validation refusal
 *      with no known code (a formula the server rejects, for example:
 *      it says what is wrong, in English, which beats a vague text);
 *   3. otherwise `fallback`, already translated by the caller.
 */
export function databaseErrorText(err: unknown, fallback: string): string {
  const known = apiErrorMessage(err, 'database')
  if (known) return known
  if (err instanceof ApiError && err.code.startsWith('VALIDATION_ERROR') && err.message) {
    return err.message
  }
  return fallback
}
