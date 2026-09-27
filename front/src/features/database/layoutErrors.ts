import type { Namespace } from '@/i18n/config'
import { ApiError } from '@/lib/api'
import { apiErrorMessage } from '@/lib/errorMessages'

/**
 * platform/translate-the-interface — the text shown for a failed action
 * in the database layouts, the global calendar and the global views.
 *
 * A server error code with a known wording wins (`<ns>:errors.<CODE>`,
 * then `errors:codes.<CODE>`). A validation refusal the interface has
 * no text for yet shows the server's own sentence, which beats a vague
 * fallback. Anything else (network, GraphQL) shows `fallback`, already
 * translated by the caller: the server's English message is for logs.
 */
export function layoutErrorMessage(
  err: unknown,
  fallback: string,
  ns: Namespace = 'databaseLayouts',
): string {
  const known = apiErrorMessage(err, ns)
  if (known) return known
  // REST answers carry the HTTP status; GraphQL answers only the code.
  const refusal =
    err instanceof ApiError && (err.status === 400 || err.code.startsWith('VALIDATION_ERROR'))
  if (refusal && err.message) return err.message
  return fallback
}
