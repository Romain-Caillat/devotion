import { useEffect, useSyncExternalStore } from 'react'
import { getBlocksByIds } from './api'
import type { Block } from './types'

/**
 * access/hide-inaccessible-objects — resolve the blocks a document
 * points at (page links, mentions) so the editor can render the ones
 * the viewer cannot read as *absent*, never as a stale title or a
 * greyed-out chip.
 *
 * The stored document keeps its references untouched: it is shared
 * with the owner (live collaboration, saves), and rewriting it here
 * would delete their links. Only the rendering changes.
 *
 * Ids are batched into one `blocksByIds` round-trip per tick. The
 * server drops unreadable and deleted ids alike, so a missing id
 * resolves to `null` and the caller cannot tell the two apart.
 */

type Entry = Block | null

const cache = new Map<string, Entry>()
const pending = new Set<string>()
const inFlight = new Set<string>()
const listeners = new Set<() => void>()
let scheduled = false
let version = 0
/** Bumped by `resetReadableBlocks`: answers to an older generation's
 * requests (another account's) are dropped on arrival. */
let generation = 0

/** Server-side cap on `blocksByIds`. */
const MAX_BATCH = 200

function notify() {
  version += 1
  for (const l of listeners) l()
}

function flush() {
  scheduled = false
  const ids = Array.from(pending)
  pending.clear()
  const gen = generation
  for (let i = 0; i < ids.length; i += MAX_BATCH) {
    const batch = ids.slice(i, i + MAX_BATCH)
    for (const id of batch) inFlight.add(id)
    getBlocksByIds(batch)
      .then((found) => {
        if (gen !== generation) return
        const byId = new Map(found.map((b) => [b.id, b]))
        for (const id of batch) cache.set(id, byId.get(id) ?? null)
      })
      .catch(() => {
        // Leave the ids unresolved: they stay hidden (fail closed) and
        // the next mount asks again.
      })
      .finally(() => {
        if (gen !== generation) return
        for (const id of batch) inFlight.delete(id)
        notify()
      })
  }
}

function request(id: string) {
  if (cache.has(id) || inFlight.has(id) || pending.has(id)) return
  pending.add(id)
  if (!scheduled) {
    scheduled = true
    queueMicrotask(flush)
  }
}

function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

/**
 * The block `id` points at, as the viewer may see it:
 * `undefined` while resolving, `null` when it is absent for them
 * (unreadable or deleted), the block otherwise.
 */
export function useReadableBlock(id: string | null | undefined): Block | null | undefined {
  // Re-render on every resolution; the snapshot is a counter so the
  // store stays cheap regardless of how many ids are cached.
  useSyncExternalStore(subscribe, () => version, () => version)
  useEffect(() => {
    if (id) request(id)
  }, [id])
  if (!id) return null
  return cache.get(id)
}

/** Seed or refresh the cache with blocks the app already holds. */
export function rememberReadableBlocks(blocks: Block[]) {
  for (const b of blocks) cache.set(b.id, b)
  notify()
}

/** Forget everything — on sign-in / sign-out, and between tests. */
export function resetReadableBlocks() {
  generation += 1
  cache.clear()
  pending.clear()
  inFlight.clear()
  scheduled = false
  notify()
}
