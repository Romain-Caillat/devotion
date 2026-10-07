/**
 * platform/work-offline, step 3 — reading without the server.
 *
 * While online, what screens read (pages, databases, their entries and
 * views) is written through to the account's vault: whole answers in
 * `queries` (keyed by a hash of the request), each block in `blocks`.
 * When the tab runs on the last known account without the server
 * (auth status `offline`), or the network is down, reads are answered
 * from there, and screens mark that content "version du …".
 *
 * Nothing here decides a conflict: saves and replays always ask the
 * server (`fetchPage`). Formulas and rollups served from here are the
 * last values the server computed.
 */
import type { Block } from '../types'
import { isOffline, subscribeConnectivity } from './connectivity'
import {
  currentVault,
  setStoragePolicyResolver,
  whenVaultReady,
  type StoragePolicy,
  type Vault,
} from './store'

// ----- when to read from the vault -----

let offlineSession = false
const sessionListeners = new Set<() => void>()

/** The tab opened the last known account without the server's word:
 *  the request gate stays closed, so reads come from the vault only. */
export function setOfflineSession(on: boolean): void {
  if (on === offlineSession) return
  offlineSession = on
  sessionListeners.forEach((l) => l())
}

/** True while the tab runs on the last known account without the server. */
export function isOfflineSession(): boolean {
  return offlineSession
}

/** True when reads should be answered from the vault. */
export function servingFromVault(): boolean {
  return offlineSession || isOffline()
}

/** Resolves once reads should come from the vault (at once when they
 *  already do). A request made while the session was still restoring
 *  waits behind the api.ts gate, which stays closed offline: racing it
 *  with this lets the screen fall back to the kept copy. */
export function whenServingFromVault(): { promise: Promise<void>; cancel: () => void } {
  let off: () => void = () => undefined
  const promise = new Promise<void>((resolve) => {
    if (servingFromVault()) return resolve()
    off = subscribeServingFromVault(() => {
      if (servingFromVault()) {
        off()
        resolve()
      }
    })
  })
  return { promise, cancel: () => off() }
}

export function subscribeServingFromVault(listener: () => void): () => void {
  sessionListeners.add(listener)
  const off = subscribeConnectivity(listener)
  return () => {
    sessionListeners.delete(listener)
    off()
  }
}

/** A failure where the server gave no answer (a network error, or a
 *  gateway saying the server is down): worth answering from the vault. */
export function isNetworkFailure(err: unknown): boolean {
  if (err instanceof TypeError) return true
  const status = (err as { status?: unknown } | null)?.status
  return status === 502 || status === 503 || status === 504
}

// ----- "version du …": which blocks on screen came from the vault -----

const served = new Map<string, number>()
const servedListeners = new Set<() => void>()

function emitServed() {
  servedListeners.forEach((l) => l())
}

/** These blocks were just shown from the vault, as saved at `at`. */
export function markServedFromVault(ids: Iterable<string>, at: number): void {
  let changed = false
  for (const id of ids) {
    if (served.get(id) !== at) {
      served.set(id, at)
      changed = true
    }
  }
  if (changed) emitServed()
}

/** These blocks were just read from the server: current again. */
export function markServedFresh(ids: Iterable<string>): void {
  let changed = false
  for (const id of ids) changed = served.delete(id) || changed
  if (changed) emitServed()
}

/** When the copy of `blockId` on screen was saved, or null when it
 *  came from the server. */
export function servedFromVaultAt(blockId: string): number | null {
  return served.get(blockId) ?? null
}

export function subscribeServed(listener: () => void): () => void {
  servedListeners.add(listener)
  return () => servedListeners.delete(listener)
}

// ----- storage policy of a block (what the vault may keep) -----

interface KnownBlock {
  parentId: string | null
  type: string
  offline?: StoragePolicy
}

const known = new Map<string, KnownBlock>()
const purgedNever = new Set<string>()

const POLICIES: readonly StoragePolicy[] = ['always', 'visited', 'never']

/** A policy this device holds for a database regardless of the copy
 *  read here (one just saved from the database menu): it wins. */
let explicitPolicy: (collectionId: string) => StoragePolicy | undefined = () => undefined

export function setExplicitPolicyLookup(fn: (collectionId: string) => StoragePolicy | undefined): void {
  explicitPolicy = fn
}

function explicitOf(id: string): StoragePolicy | undefined {
  try {
    return explicitPolicy(id)
  } catch {
    return undefined
  }
}

/** The policy of `blockId`: its own when it is a database, else its
 *  nearest database's; a standalone page is "visited". */
export function storagePolicyOf(blockId: string): StoragePolicy {
  let id: string | null = blockId
  for (let depth = 0; id && depth < 64; depth++) {
    const b = known.get(id)
    const explicit = explicitOf(id)
    if (explicit && (!b || b.type === 'collection')) return explicit
    if (!b) return 'visited'
    if (b.type === 'collection') return b.offline ?? 'visited'
    id = b.parentId
  }
  return 'visited'
}

setStoragePolicyResolver(storagePolicyOf)

/** `blockId` then its ancestors as seen in reads, nearest first (an
 *  unseen parent ends the line). */
export function lineageOf(blockId: string): string[] {
  const out: string[] = []
  let id: string | null = blockId
  for (let depth = 0; id && depth < 64; depth++) {
    out.push(id)
    id = known.get(id)?.parentId ?? null
  }
  return out
}

/** Learn where blocks sit and which databases say "never stored".
 *  A database seen as "never" for the first time this session has its
 *  records dropped from the vault at once. */
export function noteBlocks(blocks: Iterable<Block>): void {
  const newlyNever: string[] = []
  for (const b of blocks) {
    const raw = b.type === 'collection' ? (b.properties?.offline as unknown) : undefined
    const offline = POLICIES.includes(raw as StoragePolicy) ? (raw as StoragePolicy) : undefined
    known.set(b.id, { parentId: b.parentId ?? null, type: b.type, offline })
    if (offline === 'never' && !purgedNever.has(b.id)) {
      purgedNever.add(b.id)
      newlyNever.push(b.id)
    }
    if (offline !== 'never') purgedNever.delete(b.id)
  }
  const vault = currentVault()
  if (vault && newlyNever.length > 0) void purgeNever(vault).catch(() => undefined)
}

/** Drop at once what the vault keeps of databases now "never stored". */
export async function purgeNeverStored(): Promise<void> {
  const vault = currentVault()
  if (vault) await purgeNever(vault)
}

/** A database's policy just changed here (saved on this device, or
 *  learnt from another one): the store's chokepoint follows at once. */
export function notePolicy(collectionId: string, policy: StoragePolicy): void {
  const had = known.get(collectionId)
  known.set(collectionId, { parentId: had?.parentId ?? null, type: 'collection', offline: policy })
  if (policy === 'never') purgedNever.add(collectionId)
  else purgedNever.delete(collectionId)
}

/** Drop every read-cache record whose block is "never stored" (pending
 *  page bodies stay: they wait for the server). */
export async function purgeNever(vault: Vault): Promise<void> {
  const blocks = await vault.list<CachedBlock>('blocks')
  for (const { id, value } of blocks) {
    if (value.block) noteBlocks([value.block])
    if (storagePolicyOf(id) === 'never') await vault.delete('blocks', id)
  }
  const queries = await vault.list<CachedQuery>('queries')
  for (const { id, value } of queries) {
    if (value.blockIds?.some((b) => storagePolicyOf(b) === 'never')) await vault.delete('queries', id)
  }
  const docs = await vault.list<{ pending?: boolean }>('live_docs')
  for (const { id, value } of docs) {
    if (!value.pending && storagePolicyOf(id) === 'never') await vault.delete('live_docs', id)
  }
  // Pinned questions' answers (features/dashboard/keptAnswers.ts).
  const meta = await vault.list<{ blockIds?: unknown }>('meta')
  for (const { id, value } of meta) {
    const ids = value?.blockIds
    if (Array.isArray(ids) && ids.some((b) => typeof b === 'string' && storagePolicyOf(b) === 'never')) {
      await vault.delete('meta', id)
    }
  }
}

// ----- records -----

export interface CachedBlock {
  block: Block
  cachedAt: number
}

/** The GraphQL read an answer came from, so the catch-up can ask it
 *  again (the record id is a hash; the request sits sealed inside). */
export interface KeptRequest {
  name: string
  query: string
  variables: unknown
}

export interface CachedQuery {
  data: unknown
  cachedAt: number
  /** Every block the answer is about: the policy chokepoint checks them. */
  blockIds: string[]
  request?: KeptRequest
}

export function looksLikeBlock(v: unknown): v is Block {
  if (!v || typeof v !== 'object') return false
  const o = v as Partial<Block>
  return typeof o.id === 'string' && typeof o.type === 'string' && !!o.properties && typeof o.properties === 'object'
}

/** Every block found in a GraphQL or REST answer. */
export function blocksIn(data: unknown, out: Block[] = []): Block[] {
  if (Array.isArray(data)) {
    for (const item of data) blocksIn(item, out)
  } else if (data && typeof data === 'object') {
    if (looksLikeBlock(data)) out.push(data)
    else for (const v of Object.values(data)) blocksIn(v, out)
  }
  return out
}

/** Stable hash of a request, so its text (a search, a filter) never
 *  shows in clear among the ids. */
export async function requestKey(kind: string, text: string, variables: unknown): Promise<string> {
  const input = new TextEncoder().encode(`${kind}\n${text}\n${stableStringify(variables ?? null)}`)
  const digest = await crypto.subtle.digest('SHA-256', input)
  return `${kind}:${Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, '0')).join('')}`
}

function stableStringify(value: unknown): string {
  return JSON.stringify(value, (_k, v: unknown) =>
    v && typeof v === 'object' && !Array.isArray(v)
      ? Object.fromEntries(Object.entries(v as Record<string, unknown>).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)))
      : v,
  )
}

function logWriteError(err: unknown) {
  console.warn('[offline] read not kept for offline use', err)
}

/** Keep a server answer for offline reading (fire and forget). */
export function keepAnswer(
  key: string | null,
  data: unknown,
  aboutIds: string[] = [],
  opts: { partialBlocks?: boolean; request?: KeptRequest } = {},
): void {
  const vault = currentVault()
  const blocks = blocksIn(data)
  noteBlocks(blocks)
  markServedFresh([...aboutIds, ...blocks.map((b) => b.id)])
  if (!vault) return
  const cachedAt = Date.now()
  const blockIds = [...new Set([...aboutIds, ...blocks.map((b) => b.id)])]
  if (key) {
    const record: CachedQuery = { data, cachedAt, blockIds, ...(opts.request ? { request: opts.request } : {}) }
    void vault.put<CachedQuery>('queries', key, record).catch(logWriteError)
  }
  // A partial copy (the sidebar tree) must never replace a full one.
  if (opts.partialBlocks) return
  for (const block of blocks) {
    void vault.put<CachedBlock>('blocks', block.id, { block, cachedAt }).catch(logWriteError)
  }
}

/** A kept answer, or undefined. Marks what it is about as served from
 *  the vault. */
export async function keptAnswer(key: string, opts: { mark?: boolean } = {}): Promise<CachedQuery | undefined> {
  const vault = (await whenVaultReady()) ?? currentVault()
  const hit = await vault?.get<CachedQuery>('queries', key).catch(() => undefined)
  if (!hit) return undefined
  noteBlocks(blocksIn(hit.data))
  if (opts.mark !== false) markServedFromVault(hit.blockIds, hit.cachedAt)
  return hit
}

/** The kept copy of one block, or undefined. */
export async function keptBlock(id: string): Promise<CachedBlock | undefined> {
  const vault = (await whenVaultReady()) ?? currentVault()
  const hit = await vault?.get<CachedBlock>('blocks', id).catch(() => undefined)
  if (!hit) return undefined
  markServedFromVault([id], hit.cachedAt)
  return hit
}

/** Test-only. */
export function resetReadCacheForTests(): void {
  offlineSession = false
  served.clear()
  known.clear()
  purgedNever.clear()
  sessionListeners.clear()
  servedListeners.clear()
  explicitPolicy = () => undefined
  setStoragePolicyResolver(storagePolicyOf)
}
