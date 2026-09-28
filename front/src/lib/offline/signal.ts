/**
 * platform/work-offline — "what waits for the server changed". Both
 * local queues ping this after every write to their local copy, so the
 * pending-changes counter follows them without polling.
 */
const listeners = new Set<() => void>()

export function emitPendingChanged(): void {
  listeners.forEach((l) => l())
}

export function subscribePendingChanged(listener: () => void): () => void {
  listeners.add(listener)
  return () => listeners.delete(listener)
}
