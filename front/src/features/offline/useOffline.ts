import { useSyncExternalStore } from 'react'
import { isOffline, subscribeConnectivity } from '@/lib/offline/connectivity'
import { listKept, subscribeKept, type KeptVersion } from '@/lib/offline/kept'
import { listUnsentChanges, subscribeUnsentChanges, type UnsentChange } from '@/lib/unsentChanges'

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

/** Kept versions of the signed-in account, newest first. */
export function useKeptVersions(): KeptVersion[] {
  return useSyncExternalStore(subscribeKept, getKept)
}
