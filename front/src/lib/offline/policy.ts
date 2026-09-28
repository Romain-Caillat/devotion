import { setOfflinePolicy } from '@/lib/api'
import type { Block } from '@/lib/types'

/**
 * platform/work-offline, step 5 — what each database lets this device
 * keep. The policy lives on the collection (`properties.offline`);
 * absent means "visited" (owner decision 3).
 *
 * This module is the one place the interface reads it from: the page
 * tree and every opened database feed it, the database menu and the
 * "Offline" settings section read and change it. The local store and
 * the download/purge engine plug in through three seams:
 * - `getPolicy` has the signature of the store's policy resolver
 *   (`setStoragePolicyResolver(getPolicy)`);
 * - `onPolicyChanged` tells it a database changed policy (purge on
 *   "never", download on "always");
 * - `registerPurgeHandler` gives "Clear data kept on this device" its
 *   effect. Without a handler the button does nothing.
 */
export type OfflinePolicy = 'always' | 'visited' | 'never'

export const OFFLINE_POLICIES: readonly OfflinePolicy[] = ['always', 'visited', 'never']

export const DEFAULT_OFFLINE_POLICY: OfflinePolicy = 'visited'

export type PolicyChangeListener = (blockId: string, next: OfflinePolicy, previous: OfflinePolicy) => void

// With the block version it was read at: a stale copy of a database
// (an old page tree) never undoes a policy saved since.
const known = new Map<string, { policy: OfflinePolicy; version: number }>()
const subscribers = new Set<() => void>()
const changeListeners = new Set<PolicyChangeListener>()
let purgeHandler: (() => Promise<void> | void) | null = null

/** The policy a collection block carries; absent or unknown → visited. */
export function policyOf(block: Pick<Block, 'properties'>): OfflinePolicy {
  const raw = block.properties?.offline
  return raw === 'always' || raw === 'never' || raw === 'visited' ? raw : DEFAULT_OFFLINE_POLICY
}

/** The policy of `blockId` as last seen on this device. */
export function getPolicy(blockId: string): OfflinePolicy {
  return known.get(blockId)?.policy ?? DEFAULT_OFFLINE_POLICY
}

/** The policy of `blockId` when this device learnt one for it (a
 *  database read or a policy saved here), else undefined. */
export function knownPolicy(blockId: string): OfflinePolicy | undefined {
  return known.get(blockId)?.policy
}

/** `sighting`: learnt from a read, not set here. A database sighted
 *  for the first time is not a change: its data was stored (or not)
 *  under the policy it already had. Returns whether anything moved. */
function record(blockId: string, next: OfflinePolicy, version: number, sighting: boolean): boolean {
  const had = known.get(blockId)
  if (had && version < had.version) return false
  const previous = getPolicy(blockId)
  known.set(blockId, { policy: next, version: Math.max(version, had?.version ?? 0) })
  if (previous === next) return !had
  if (had || !sighting) changeListeners.forEach((l) => l(blockId, next, previous))
  return true
}

function notify(): void {
  subscribers.forEach((s) => s())
}

/** Learn the policies of the collections among `blocks` (page tree,
 *  an opened database). Other kinds are ignored. */
export function rememberCollections(
  blocks: Array<Pick<Block, 'id' | 'type' | 'properties'> & { version?: number }>,
): void {
  let changed = false
  for (const b of blocks) {
    if (b.type !== 'collection') continue
    if (record(b.id, policyOf(b), b.version ?? 0, true)) changed = true
  }
  if (changed) notify()
}

/** Record a policy this device just set, as of block `version`. */
export function setPolicy(blockId: string, next: OfflinePolicy, version = 0): void {
  if (record(blockId, next, version, false)) notify()
}

/** Save a policy on the server, then apply it here. Returns the
 *  updated collection. */
export async function saveOfflinePolicy(blockId: string, next: OfflinePolicy): Promise<Block> {
  const updated = await setOfflinePolicy(blockId, next)
  setPolicy(blockId, policyOf(updated), updated.version)
  return updated
}

/** Every database seen on this device, with its policy. */
export function knownPolicies(): Array<{ id: string; policy: OfflinePolicy }> {
  return [...known].map(([id, { policy }]) => ({ id, policy }))
}

/** For `useSyncExternalStore`: any policy learnt or changed. */
export function subscribePolicies(listener: () => void): () => void {
  subscribers.add(listener)
  return () => subscribers.delete(listener)
}

/** Called with (database, new policy, old policy) on every real change. */
export function onPolicyChanged(listener: PolicyChangeListener): () => void {
  changeListeners.add(listener)
  return () => changeListeners.delete(listener)
}

/** The local store registers how to drop what it keeps for reading.
 *  Returns the unregister function. */
export function registerPurgeHandler(fn: () => Promise<void> | void): () => void {
  purgeHandler = fn
  return () => {
    if (purgeHandler === fn) purgeHandler = null
  }
}

/** Drop what this device keeps for reading (never the changes that
 *  wait for the server). A no-op until the local store registered. */
export async function purgeLocalReadCache(): Promise<void> {
  await purgeHandler?.()
}

/** Tests only. */
export function resetPoliciesForTests(): void {
  known.clear()
  subscribers.clear()
  changeListeners.clear()
  purgeHandler = null
}
