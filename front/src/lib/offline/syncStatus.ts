/**
 * platform/work-offline, step 5 — when this device last caught up with
 * each database (sync.ts writes it, Settings shows it).
 */
const lastSynced = new Map<string, number>()
const listeners = new Set<() => void>()

function emit() {
  listeners.forEach((l) => l())
}

/** When this device last caught up with `collectionId`, or null. */
export function lastSyncedAt(collectionId: string): number | null {
  return lastSynced.get(collectionId) ?? null
}

export function setLastSynced(collectionId: string, at: number | null): void {
  if (at === null) lastSynced.delete(collectionId)
  else lastSynced.set(collectionId, at)
  emit()
}

export function clearLastSynced(): void {
  lastSynced.clear()
  emit()
}

export function subscribeSyncStatus(listener: () => void): () => void {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

/** Test-only. */
export function resetSyncStatusForTests(): void {
  lastSynced.clear()
  listeners.clear()
}
