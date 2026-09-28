import { useSyncExternalStore } from 'react'
import { isOffline, subscribeConnectivity } from '@/lib/offline/connectivity'
import { listKept, subscribeKept, type KeptVersion } from '@/lib/offline/kept'
import { listUnsentChanges, subscribeUnsentChanges, type UnsentChange } from '@/lib/unsentChanges'
import { servingFromVault, subscribeServingFromVault } from '@/lib/offline/readCache'

/** platform/work-offline — the browser is offline or the server silent. */
export function useIsOffline(): boolean {
  return useSyncExternalStore(subscribeConnectivity, isOffline)
}

// The list is rebuilt only when a queue or the connection says it
// changed: `useSyncExternalStore` needs the same array between changes.
let unsent: UnsentChange[] | null = null

function subscribeUnsent(listener: () => void): () => void {
  return subscribeUnsentChanges(() => {
    unsent = null
    listener()
  })
}

function getUnsent(): UnsentChange[] {
  unsent ??= listUnsentChanges()
  return unsent
}

/** What waits for the server, oldest first. */
export function useUnsentChanges(): UnsentChange[] {
  return useSyncExternalStore(subscribeUnsent, getUnsent)
}

function getKept(): KeptVersion[] {
  return listKept()
}

// ----- platform/work-offline, step 4 — "waiting" marks -----

let pendingIds: ReadonlySet<string> | null = null

function subscribePendingIds(listener: () => void): () => void {
  return subscribeUnsentChanges(() => {
    pendingIds = null
    listener()
  })
}

function getPendingIds(): ReadonlySet<string> {
  pendingIds ??= new Set(listUnsentChanges().map((c) => c.target))
  return pendingIds
}

/** True while a change made on this device to `id` waits for the
 *  server (a create, cells, a title, a body, a trash). */
export function useIsPending(id: string): boolean {
  return useSyncExternalStore(subscribePendingIds, getPendingIds).has(id)
}

/** True while reads come from this device's vault (no server). */
export function useServingFromVault(): boolean {
  return useSyncExternalStore(subscribeServingFromVault, servingFromVault)
}

/** Kept versions of the signed-in account, newest first. */
export function useKeptVersions(): KeptVersion[] {
  return useSyncExternalStore(subscribeKept, getKept)
}
