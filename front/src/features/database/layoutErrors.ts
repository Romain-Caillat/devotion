import type { Namespace } from '@/i18n/config'
import { apiErrorMessage } from '@/lib/errorMessages'

/**
 * platform/translate-the-interface — the text shown for a failed action
 * in the database layouts, the global calendar and the global views.
 *
 * A server error code with a known wording wins (`<ns>:errors.<CODE>`,
 * then `errors:codes.<CODE>`). Anything else shows `fallback`, already
 * translated by the caller: the server's English message is for logs.
 */
export function layoutErrorMessage(
  err: unknown,
  fallback: string,
  ns: Namespace = 'databaseLayouts',
): string {
  return apiErrorMessage(err, ns) ?? fallback
}
