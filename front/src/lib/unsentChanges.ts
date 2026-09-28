/**
 * access/account-menu — what signing out would leave behind: edits of
 * the signed-in account the server does not have yet (titles and
 * bodies in the save queue, page bodies edited live while offline).
 * They stay on this device under the account's id and are sent at its
 * next sign-in here, but not before.
 */
import { flushAll, hasUnsentEdits, listUnsentEdits, retryNow } from './saveQueue'
import { hasOfflineStates, listOfflineStates, replayNow, replayOfflineStates } from './liveBody'
import { isOffline, onServerBack, subscribeConnectivity } from './offline/connectivity'
import { subscribePendingChanged } from './offline/signal'
import { flush as flushOutbox, pendingOps, type OutboxOp } from './offline/outbox'

/**
 * platform/work-offline — one line of the pending-changes list: what
 * waits (a page title, a page body, an entry or page created, cells,
 * a trash), where (the page or entry), since when.
 */
export type UnsentKind = 'title' | 'body' | 'createEntry' | 'setCells' | 'trash' | 'createPage'

export interface UnsentChange {
  kind: UnsentKind
  target: string
  at: number
  /** Columns, for queued cell changes. */
  cells?: string[]
}

function outboxLine(op: OutboxOp): UnsentChange {
  const at = Date.parse(op.at)
  const base = { target: op.target, at: Number.isNaN(at) ? 0 : at }
  if (op.kind === 'setTitle') return { ...base, kind: 'title' }
  if (op.kind === 'setCells') return { ...base, kind: 'setCells', cells: Object.keys(op.payload.values ?? {}) }
  return { ...base, kind: op.kind }
}

/** Everything of the signed-in account that waits for the server, the
 *  oldest first. Offline, a page open in an editor counts too: its
 *  edits are only on this device until the server answers. */
export function listUnsentChanges(): UnsentChange[] {
  const out: UnsentChange[] = listUnsentEdits().map((e) => ({
    kind: e.field === 'title' ? 'title' : 'body',
    target: e.blockId,
    at: e.at,
  }))
  const bodies = new Set(out.filter((c) => c.kind === 'body').map((c) => c.target))
  for (const { pageId, at } of listOfflineStates({ includeOpen: isOffline() })) {
    if (!bodies.has(pageId)) out.push({ kind: 'body', target: pageId, at })
  }
  out.push(...pendingOps().map(outboxLine))
  return out.sort((a, b) => a.at - b.at)
}

/** Called whenever the list may have changed (a queue wrote its local
 *  copy, the connection came or went). */
export function subscribeUnsentChanges(listener: () => void): () => void {
  const a = subscribePendingChanged(listener)
  const b = subscribeConnectivity(listener)
  return () => {
    a()
    b()
  }
}

// The server answers again: send what waits without waiting for the
// next backoff step.
onServerBack(() => {
  retryNow()
  replayNow()
})

export function hasUnsentChanges(): boolean {
  return hasUnsentEdits() || hasOfflineStates() || pendingOps().length > 0
}

/** Give waiting edits one chance to reach the server, for at most
 *  `timeoutMs`: a server that does not answer must not hold the
 *  sign-out. */
export async function trySendingUnsentChanges(timeoutMs = 3_000): Promise<void> {
  let timer: ReturnType<typeof setTimeout> | undefined
  const deadline = new Promise<void>((resolve) => {
    timer = setTimeout(resolve, timeoutMs)
  })
  try {
    await Promise.race([
      Promise.allSettled([flushAll(), replayOfflineStates(), flushOutbox()]).then(() => undefined),
      deadline,
    ])
  } finally {
    clearTimeout(timer)
  }
}
