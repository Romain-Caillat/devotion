/**
 * platform/work-offline, step 3 — the urql exchange that keeps GraphQL
 * reads for offline use and answers them from the vault without the
 * server. Placed right before `fetchExchange`.
 *
 * - Online: a successful read of a page, a database (its entries, views,
 *   totals, relations) is written through to the vault; blocks of a
 *   database marked "never stored" are refused by the vault itself.
 * - Offline session (the last account opened without the server) or
 *   network down: the read is answered from the vault and never reaches
 *   `fetchExchange`, so the closed request gate is never touched.
 * - Online, but the request got no answer: the kept answer, if any,
 *   stands in for the network error.
 * Something never read here answers `OFFLINE_UNAVAILABLE`.
 */
import {
  makeResult,
  stringifyDocument,
  type Exchange,
  type Operation,
  type OperationResult,
} from '@urql/core'
import { filter, fromPromise, fromValue, merge, mergeMap, pipe, share } from 'wonka'
import { overlayPending, pendingBlock, queuedOps } from './overlay'
import {
  isOfflineSession,
  keepAnswer,
  keptAnswer,
  requestKey,
} from './readCache'

/** Reads of what a person opens: pages, databases and their views. */
export const KEPT_OPERATIONS: ReadonlySet<string> = new Set([
  'Block',
  'CollectionEntries',
  'FilteredCollectionEntries',
  'LinkedView',
  'CollectionViews',
  'BlocksByIds',
  'CollectionTotals',
  'IncomingRelations',
])

function operationName(op: Operation): string | null {
  for (const def of op.query.definitions) {
    if (def.kind === 'OperationDefinition') return def.name?.value ?? null
  }
  return null
}

/** Block ids named by the request itself (the page, the database). */
export function idsOfVariables(variables: unknown): string[] {
  if (!variables || typeof variables !== 'object') return []
  const out: string[] = []
  for (const [k, v] of Object.entries(variables as Record<string, unknown>)) {
    if ((k === 'id' || k.endsWith('Id')) && typeof v === 'string') out.push(v)
    if (k === 'ids' && Array.isArray(v)) out.push(...v.filter((x): x is string => typeof x === 'string'))
  }
  return out
}

/** The vault key of a GraphQL read: its name, text and variables. */
export function gqlRequestKey(name: string, query: string, variables: unknown): Promise<string> {
  return requestKey(`gql:${name}`, query, variables)
}

const keyOf = (op: Operation) => gqlRequestKey(operationName(op) ?? '', stringifyDocument(op.query), op.variables)

function unavailable(op: Operation): OperationResult {
  return makeResult(op, {
    data: null,
    errors: [{ message: 'Not available offline on this device', extensions: { code: 'OFFLINE_UNAVAILABLE' } }],
  })
}

/** A kept answer, with this device's queued writes laid over it: an
 *  entry created offline is in its list, a changed cell shows its new
 *  value, a page created offline opens. */
async function fromVault(op: Operation, otherwise?: OperationResult): Promise<OperationResult> {
  const hit = await keptAnswer(await keyOf(op)).catch(() => undefined)
  const variables = (op.variables ?? {}) as Record<string, unknown>
  const collectionId = typeof variables.collectionId === 'string' ? variables.collectionId : undefined
  if (hit) {
    const data = overlayPending(hit.data as Record<string, unknown>, queuedOps(), { collectionId })
    return makeResult(op, { data })
  }
  if (operationName(op) === 'Block' && typeof variables.id === 'string') {
    const block = pendingBlock(variables.id, queuedOps())
    if (block) return makeResult(op, { data: { block } })
  }
  return otherwise ?? unavailable(op)
}

/** The server gave no answer (no response, or a gateway saying it is
 *  down). A refusal (401 of a revoked wall…) is an answer: never
 *  covered by the vault. */
function noAnswer(result: OperationResult): boolean {
  const status = (result.error?.response as { status?: unknown } | undefined)?.status
  return typeof status !== 'number' || status === 502 || status === 503 || status === 504
}

async function keep(op: Operation, data: unknown): Promise<void> {
  const request = { name: operationName(op) ?? '', query: stringifyDocument(op.query), variables: op.variables ?? null }
  keepAnswer(await keyOf(op), data, idsOfVariables(op.variables), { request })
}

/**
 * `skip`: true when nothing may be kept nor answered from the vault
 * (a guest link).
 */
export function vaultExchange(opts: { skip: () => boolean }): Exchange {
  return ({ forward }) =>
    (ops$) => {
      const decided$ = pipe(
        ops$,
        mergeMap((op) => {
          const name = op.kind === 'query' ? operationName(op) : null
          const kept = !!name && KEPT_OPERATIONS.has(name) && !opts.skip()
          // An offline session has no server to ask (the request gate is
          // closed). Otherwise the server is asked, and its silence is
          // answered from the vault below.
          const local = kept && isOfflineSession()
          return fromValue({ op, kept, local })
        }),
        share,
      )
      const local$ = pipe(
        decided$,
        filter((d) => d.local),
        mergeMap((d) => fromPromise(fromVault(d.op))),
      )
      const forwarded$ = pipe(
        decided$,
        filter((d) => !d.local),
        mergeMap((d) => fromValue(d.op)),
        forward,
      )
      const answered$ = pipe(
        forwarded$,
        mergeMap((result) => {
          const op = result.operation
          const name = op.kind === 'query' ? operationName(op) : null
          if (!name || !KEPT_OPERATIONS.has(name) || opts.skip()) return fromValue(result)
          // The catch-up (sync.ts) keeps its own reads, in its own vault.
          if (op.context.offlineSync) return fromValue(result)
          if (!result.error && result.data) {
            void keep(op, result.data).catch(() => undefined)
            return fromValue(result)
          }
          if (result.error?.networkError && noAnswer(result)) return fromPromise(fromVault(op, result))
          return fromValue(result)
        }),
      )
      return merge([local$, answered$])
    }
}
