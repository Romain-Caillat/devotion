import { apiErrorMessage } from '@/lib/errorMessages'

/**
 * platform/translate-the-interface — the text shown when a database
 * call fails, in the language on screen: the translated text of the
 * server's error code (`database:errors.<CODE>`, then
 * `errors:codes.<CODE>`), else `fallback`, already translated by the
 * caller. The server's English sentence is for logs only.
 */
export function databaseErrorText(err: unknown, fallback: string): string {
  return apiErrorMessage(err, 'database') ?? fallback
}
