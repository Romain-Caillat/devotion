/**
 * platform/work-offline — what to do with a write the server did not
 * take. Nothing a person typed is ever dropped:
 * - `retry`: the server may take it later (no answer, session expired,
 *   timeout, rate limit, server error). Kept in its queue, sent again.
 * - `keep`: the server will keep saying no (gone or no longer
 *   accessible, invalid, read-only device). It becomes a kept version
 *   the person can copy, re-create or abandon.
 */
import type { ApiError } from '../api'

export type RefusalOutcome = 'retry' | 'keep'

const RETRY_STATUSES = [401, 408, 429]

export function classifyRefusal(err: unknown, opts: { alsoRetry?: number[] } = {}): RefusalOutcome {
  const status = (err as Partial<ApiError> | null)?.status
  if (typeof status !== 'number') return 'retry'
  if (status < 400 || status >= 500) return 'retry'
  if (RETRY_STATUSES.includes(status) || opts.alsoRetry?.includes(status)) return 'retry'
  return 'keep'
}

/** The server's code for a refusal, `HTTP_<status>` when it gave none. */
export function refusalCode(err: unknown): string {
  const e = err as Partial<ApiError> | null
  if (e && typeof e.code === 'string' && e.code && e.code !== 'UNKNOWN_ERROR' && e.code !== 'HTTP_ERROR') {
    return e.code
  }
  if (e?.status === 404) return 'NOT_FOUND'
  return typeof e?.status === 'number' ? `HTTP_${e.status}` : 'UNKNOWN_ERROR'
}

export function refusalParams(err: unknown): Record<string, unknown> | undefined {
  const params = (err as Partial<ApiError> | null)?.params
  return params && typeof params === 'object' ? params : undefined
}
