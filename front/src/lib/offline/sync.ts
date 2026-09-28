/**
 * platform/work-offline, step 5 — keeping this device's copy of each
 * database up to date. Two devices of one account only ever talk
 * through the server: what another device changed reaches this one by
 * the catch-up below, never directly.
 *
 * Which databases: every one this device keeps something of (visited,
 * so its block sits in the vault), and every one marked "always".
 * "Never" ones are skipped, and purged the moment they turn "never".
 *
 * One pass over a database:
 * 1. the delta: `changedSince` from its resume point (vault `meta`,
 *    `sync:<id>`) until `nextCursor` is null; changed blocks go into
 *    `blocks`, trashed ones leave `blocks`, cached answers and held
 *    page copies; the last page's `resumeFrom` is the next resume point
 *    (the server keeps it a minute behind now: re-reading is harmless);
 * 2. once a day (so also on the first pass after more than a day
 *    offline), the reconcile: an entry kept here that `entryIds` no
 *    longer lists was deleted for good or is no longer readable, and
 *    goes too;
 * 3. cached answers: every kept answer has changed blocks replaced and
 *    gone ones removed in place, then the answers about this database
 *    (entries of each view, views, totals) are asked again, so that
 *    filters and sort order stay the server's. Offline reads then show
 *    the catch-up;
 * 4. "always": the database, its views and the entries of each view are
 *    read once as the screens read them, so it opens offline without
 *    ever having been opened here. Entry bodies come with the delta
 *    (the same row the page reads).
 *
 * Nothing that waits for the server is ever removed here: a block with
 * a queued write, a pending title or a pending page body stays.
 *
 * Runs at start (when the server answers), when the server comes back,
 * every 15 minutes while online, and shortly after a realtime change
 * of a database it follows.
 */
import { createRequest, formatDocument, stringifyDocument } from '@urql/core'
import type { DocumentNode } from 'graphql'
import { pipe, subscribe } from 'wonka'
import {
  fetchPage,
  filteredEntriesVariables,
  graphqlApiError,
  type ApiError,
} from '../api'
import { graphqlClient } from '../graphql'
import { dropHeldCopies, listOfflineStates } from '../liveBody'
import {
  BLOCK_CHANGED_SUBSCRIPTION,
  BLOCK_QUERY,
  CHANGED_SINCE_QUERY,
  COLLECTION_VIEWS_QUERY,
  ENTRY_IDS_QUERY,
  FILTERED_COLLECTION_ENTRIES_QUERY,
} from '../queries'
import { listUnsentEdits } from '../saveQueue'
import { parseViewConfig, type Block } from '../types'
import type { BlockChangeEvent } from '../useBlockChangeSubscription'
import { onServerBack } from './connectivity'
import { pendingOps } from './outbox'
import { knownPolicies, onPolicyChanged, registerPurgeHandler } from './policy'
import {
  blocksIn,
  isNetworkFailure,
  looksLikeBlock,
  noteBlocks,
  notePolicy,
  purgeNever,
  servingFromVault,
  storagePolicyOf,
  subscribeServingFromVault,
  type CachedBlock,
  type CachedQuery,
  type KeptRequest,
} from './readCache'
import { wipeOnSignOut, type Vault } from './store'
import { gqlRequestKey, idsOfVariables } from './vaultExchange'
import { onVaultActivated } from './vaultSession'
import { clearLastSynced, setLastSynced } from './syncStatus'

export { lastSyncedAt, subscribeSyncStatus } from './syncStatus'

// ----- what the server is asked -----

export interface ChangeCursor {
  updatedAt: string
  id: string
}

export interface ChangedPage {
  blocks: Block[]
  nextCursor: ChangeCursor | null
  resumeFrom: ChangeCursor | null
}

/** How the catch-up reaches the server (a fake one in tests). */
export interface SyncTransport {
  changedSince(collectionId: string, after: ChangeCursor | null): Promise<ChangedPage>
  entryIds(collectionId: string): Promise<string[]>
  /** Run a kept GraphQL read against the server; its `data`. */
  query(request: KeptRequest): Promise<unknown>
  /** The server's copy of one block. */
  page(id: string): Promise<Block>
  /** Realtime changes while online; returns the unsubscribe. */
  subscribe?(onChange: (event: BlockChangeEvent) => void): () => void
}

const PAGE_LIMIT = 500

async function runGql(request: KeptRequest): Promise<unknown> {
  const result = await graphqlClient
    .query(request.query, (request.variables ?? {}) as Record<string, unknown>, {
      requestPolicy: 'network-only',
      offlineSync: true,
    })
    .toPromise()
  if (result.error?.networkError) throw result.error.networkError
  if (result.error) throw graphqlApiError(result.error)
  return result.data
}

export const serverTransport: SyncTransport = {
  async changedSince(collectionId, after) {
    const data = (await runGql(requestOf('ChangedSince', CHANGED_SINCE_QUERY, {
      collectionId,
      after: cursorOf(after),
      limit: PAGE_LIMIT,
    }))) as { changedSince: ChangedPage }
    const page = data.changedSince
    return { blocks: page.blocks, nextCursor: cursorOf(page.nextCursor), resumeFrom: cursorOf(page.resumeFrom) }
  },
  async entryIds(collectionId) {
    const data = (await runGql(requestOf('EntryIds', ENTRY_IDS_QUERY, { collectionId }))) as {
      entryIds: string[]
    }
    return data.entryIds
  },
  query: runGql,
  page: (id) => fetchPage(id),
  subscribe(onChange) {
    const { unsubscribe } = pipe(
      graphqlClient.subscription<{ blockChanged: BlockChangeEvent }>(BLOCK_CHANGED_SUBSCRIPTION, {}),
      subscribe((result) => {
        if (result.data?.blockChanged) onChange(result.data.blockChanged)
      }),
    )
    return unsubscribe
  },
}

/** A read as the screens send it (same text, so the same vault key):
 *  the client's `cacheExchange` adds `__typename` before the vault
 *  exchange sees the document, so the key is taken on that form. */
export function requestOf(name: string, doc: DocumentNode, variables: Record<string, unknown>): KeptRequest {
  return { name, query: stringifyDocument(formatDocument(createRequest(doc, variables).query)), variables }
}

/** A cursor as the server takes it back (`__typename` and the like dropped). */
const cursorOf = (c: ChangeCursor | null | undefined): ChangeCursor | null =>
  c ? { updatedAt: c.updatedAt, id: c.id } : null

// ----- per-database record -----

export interface SyncRecord {
  cursor: ChangeCursor | null
  /** Last pass that reached the end of the delta (ms). */
  syncedAt: number
  /** Last reconcile against `entryIds` (ms). */
  reconciledAt: number
  /** "Always": when the views and their entries were last read (ms). */
  prefetchedAt?: number
}

export const syncMetaKey = (collectionId: string) => `sync:${collectionId}`
const META_PREFIX = 'sync:'
export const RECONCILE_EVERY_MS = 24 * 60 * 60 * 1000
export const SYNC_EVERY_MS = 15 * 60 * 1000
const REALTIME_DELAY_MS = 1_500
const PARALLEL_READS = 3

// ----- helpers -----

export interface SyncContext {
  vault: Vault
  transport: SyncTransport
  now?: () => number
  /** False once the pass must stop writing (set by `syncCollection`). */
  alive?: () => boolean
}

const isGone = (err: unknown) => (err as ApiError | null)?.code === 'NOT_FOUND'

/** Blocks with work waiting for the server: never removed here. */
function pendingIds(): Set<string> {
  const out = new Set<string>()
  for (const op of pendingOps()) out.add(op.target)
  for (const e of listUnsentEdits()) out.add(e.blockId)
  for (const s of listOfflineStates({ includeOpen: true })) out.add(s.pageId)
  return out
}

async function parallel<T>(items: T[], limit: number, fn: (item: T) => Promise<void>): Promise<void> {
  let next = 0
  const worker = async () => {
    while (next < items.length) await fn(items[next++])
  }
  await Promise.all(Array.from({ length: Math.min(limit, items.length) }, worker))
}

/** Replace changed blocks and drop gone ones inside a kept answer.
 *  `gone`: the answer is about a removed block itself. */
export function patchAnswer(
  data: unknown,
  fresh: Map<string, Block>,
  removed: Set<string>,
): { data: unknown; changed: boolean; gone: boolean } {
  let changed = false
  let gone = false
  const walk = (v: unknown): unknown => {
    if (Array.isArray(v)) {
      const out: unknown[] = []
      for (const item of v) {
        if (looksLikeBlock(item) && removed.has(item.id)) {
          changed = true
          continue
        }
        out.push(walk(item))
      }
      return out
    }
    if (!v || typeof v !== 'object') return v
    if (looksLikeBlock(v)) {
      if (removed.has(v.id)) gone = true
      const next = fresh.get(v.id)
      if (next && (next.version ?? 0) >= (v.version ?? 0) && next !== v) {
        changed = true
        return next
      }
      return v
    }
    const out: Record<string, unknown> = {}
    for (const [k, inner] of Object.entries(v)) out[k] = walk(inner)
    return out
  }
  const next = walk(data)
  return { data: changed ? next : data, changed, gone }
}

async function keepRead(
  ctx: SyncContext,
  key: string,
  request: KeptRequest,
  data: unknown,
  skipBlocks: Set<string>,
): Promise<void> {
  if (ctx.alive && !ctx.alive()) return
  const blocks = blocksIn(data)
  noteBlocks(blocks)
  const cachedAt = (ctx.now ?? Date.now)()
  const blockIds = [...new Set([...idsOfVariables(request.variables), ...blocks.map((b) => b.id)])]
  await ctx.vault.put<CachedQuery>('queries', key, { data, cachedAt, blockIds, request })
  for (const b of blocks) {
    if (!skipBlocks.has(b.id)) await ctx.vault.put<CachedBlock>('blocks', b.id, { block: b, cachedAt })
  }
}

function fenced(vault: Vault, alive: () => boolean): Vault {
  return {
    ...vault,
    get: (st, id) => vault.get(st, id),
    list: (st) => vault.list(st),
    put: async (st, id, value) => {
      if (alive()) await vault.put(st, id, value)
    },
    delete: async (st, id) => {
      if (alive()) await vault.delete(st, id)
    },
    clear: async (list) => {
      if (alive()) await vault.clear(list)
    },
  }
}

/** Drop what is kept of `ids` for reading (blocks, held page copies). */
async function dropBlocks(vault: Vault, ids: Set<string>): Promise<void> {
  for (const id of ids) {
    await vault.delete('blocks', id)
    const doc = await vault.get<{ pending?: boolean }>('live_docs', id)
    if (doc && !doc.pending) await vault.delete('live_docs', id)
  }
  if (ids.size > 0) dropHeldCopies((pageId) => ids.has(pageId))
}

async function patchQueries(vault: Vault, fresh: Map<string, Block>, removed: Set<string>): Promise<void> {
  if (fresh.size === 0 && removed.size === 0) return
  for (const { id, value } of await vault.list<CachedQuery>('queries')) {
    if (!id.startsWith('gql:')) continue
    const patched = patchAnswer(value.data, fresh, removed)
    if (patched.gone) {
      await vault.delete('queries', id)
      continue
    }
    if (!patched.changed) continue
    await vault.put<CachedQuery>('queries', id, {
      ...value,
      data: patched.data,
      blockIds: value.blockIds.filter((b) => !removed.has(b)),
    })
  }
}

/** Ask again every kept answer about `collectionId` (and keep it). */
async function refreshAnswers(
  ctx: SyncContext,
  collectionId: string,
  skipBlocks: Set<string>,
  alreadyAsked: Set<string>,
): Promise<void> {
  const about = (await ctx.vault.list<CachedQuery>('queries')).filter(
    (q) =>
      q.id.startsWith('gql:') &&
      !alreadyAsked.has(q.id) &&
      q.value.request &&
      q.value.blockIds.includes(collectionId),
  )
  await parallel(about, PARALLEL_READS, async ({ id, value }) => {
    try {
      const data = await ctx.transport.query(value.request!)
      await keepRead(ctx, id, value.request!, data, skipBlocks)
    } catch (err) {
      if (isGone(err)) await ctx.vault.delete('queries', id)
      else if (isNetworkFailure(err)) throw err
      // Anything else: the patched copy stays.
    }
  })
}

/** "Always": read the database as its screens do, and keep it.
 *  Returns the keys of the answers it kept. */
async function prefetch(ctx: SyncContext, collectionId: string, skipBlocks: Set<string>): Promise<Set<string>> {
  const asked = new Set<string>()
  const run = async (request: KeptRequest) => {
    const data = await ctx.transport.query(request)
    const key = await gqlRequestKey(request.name, request.query, request.variables)
    await keepRead(ctx, key, request, data, skipBlocks)
    asked.add(key)
    return data
  }
  await run(requestOf('Block', BLOCK_QUERY, { id: collectionId }))
  const views = ((await run(requestOf('CollectionViews', COLLECTION_VIEWS_QUERY, { collectionId }))) as {
    collectionViews?: Block[]
  }).collectionViews ?? []
  const seen = new Set<string>()
  const reads: KeptRequest[] = []
  for (const view of views) {
    const variables = filteredEntriesVariables(collectionId, parseViewConfig(view.properties ?? {}))
    const request = requestOf('FilteredCollectionEntries', FILTERED_COLLECTION_ENTRIES_QUERY, variables)
    const sig = JSON.stringify(request.variables)
    if (seen.has(sig)) continue
    seen.add(sig)
    reads.push(request)
  }
  await parallel(reads, PARALLEL_READS, async (r) => {
    await run(r)
  })
  return asked
}

/** Drop everything kept for reading about a database (not what waits). */
async function forgetCollection(vault: Vault, collectionId: string): Promise<void> {
  const pending = pendingIds()
  const ids = new Set<string>([collectionId])
  for (const { id, value } of await vault.list<CachedBlock>('blocks')) {
    if (value.block?.parentId === collectionId) ids.add(id)
  }
  for (const id of pending) ids.delete(id)
  await dropBlocks(vault, ids)
  for (const { id, value } of await vault.list<CachedQuery>('queries')) {
    if (value.blockIds?.includes(collectionId)) await vault.delete('queries', id)
  }
  await patchQueries(vault, new Map(), ids)
  await vault.delete('meta', syncMetaKey(collectionId))
  setLastSynced(collectionId, null)
}

// ----- one pass over one database -----

/** Per database, bumped when its policy turns "never": a pass still
 *  running for it stops writing. */
const epochs = new Map<string, number>()
const epochOf = (id: string) => epochs.get(id) ?? 0

export interface PassResult {
  upserted: number
  removed: number
  reconciled: boolean
  prefetched: boolean
}

/**
 * Catch up with one database. Throws on a network failure (the caller
 * stops and waits for the server); a database gone or no longer
 * readable is forgotten here.
 */
export async function syncCollection(
  ctx: SyncContext,
  collectionId: string,
  opts: { forcePrefetch?: boolean } = {},
): Promise<PassResult | null> {
  const policy = storagePolicyOf(collectionId)
  if (policy === 'never') return null
  const now = (ctx.now ?? Date.now)()
  const epoch = epochOf(collectionId)
  const alive = () => epochOf(collectionId) === epoch
  // Once the database turns "never", this pass writes nothing more (a
  // stale copy it holds would even tell the chokepoint otherwise).
  const vault = fenced(ctx.vault, alive)
  ctx = { ...ctx, vault, alive }
  const { transport } = ctx
  const record: SyncRecord = (await vault.get<SyncRecord>('meta', syncMetaKey(collectionId))) ?? {
    cursor: null,
    syncedAt: 0,
    reconciledAt: 0,
  }

  const fresh = new Map<string, Block>()
  const removed = new Set<string>()
  let resume = record.cursor
  let reconciled = false
  let collectionChanged = false
  try {
    // The database itself (its columns, its policy) is not in the delta.
    const collection = await transport.page(collectionId)
    const kept = await vault.get<CachedBlock>('blocks', collectionId)
    if (!kept || (collection.version ?? 0) > (kept.block.version ?? 0)) {
      collectionChanged = !!kept
      fresh.set(collection.id, collection)
    }
    let after = record.cursor
    for (;;) {
      const page = await transport.changedSince(collectionId, after)
      for (const b of page.blocks) {
        if (b.alive === false) {
          fresh.delete(b.id)
          removed.add(b.id)
        } else {
          removed.delete(b.id)
          fresh.set(b.id, b)
        }
      }
      if (page.resumeFrom) resume = cursorOf(page.resumeFrom)
      if (!page.nextCursor) break
      after = cursorOf(page.nextCursor)
    }
    if (now - record.reconciledAt >= RECONCILE_EVERY_MS) {
      const ids = new Set(await transport.entryIds(collectionId))
      for (const { id, value } of await vault.list<CachedBlock>('blocks')) {
        const b = value.block
        if (b?.type === 'page' && b.parentId === collectionId && !ids.has(id) && !fresh.has(id)) removed.add(id)
      }
      reconciled = true
    }
  } catch (err) {
    if (isGone(err)) {
      if (alive()) await forgetCollection(vault, collectionId)
      return null
    }
    throw err
  }
  if (!alive()) return null

  const pending = pendingIds()
  for (const id of pending) removed.delete(id)
  noteBlocks(fresh.values())
  for (const b of fresh.values()) {
    await vault.put<CachedBlock>('blocks', b.id, { block: b, cachedAt: now })
  }
  await dropBlocks(vault, removed)
  await patchQueries(vault, fresh, removed)
  if (!alive()) return null

  const skip = new Set(fresh.keys())
  let prefetched = false
  let asked = new Set<string>()
  // A new or changed view may read entries never read here yet.
  const viewsMoved = [...fresh.values()].some((b) => b.type === 'collection-view')
  const wantsPrefetch =
    storagePolicyOf(collectionId) === 'always' && (opts.forcePrefetch || !record.prefetchedAt || viewsMoved)
  if (wantsPrefetch) {
    asked = await prefetch(ctx, collectionId, skip)
    prefetched = true
  }
  if (fresh.size > 0 || removed.size > 0 || collectionChanged) {
    await refreshAnswers(ctx, collectionId, skip, asked)
  }
  if (!alive()) return null

  const next: SyncRecord = {
    cursor: resume,
    syncedAt: now,
    reconciledAt: reconciled ? now : record.reconciledAt,
    ...(prefetched ? { prefetchedAt: now } : record.prefetchedAt ? { prefetchedAt: record.prefetchedAt } : {}),
  }
  await vault.put<SyncRecord>('meta', syncMetaKey(collectionId), next)
  setLastSynced(collectionId, now)
  return { upserted: fresh.size, removed: removed.size, reconciled, prefetched }
}

/** The databases this device follows: kept here, or "always". */
export async function followedCollections(vault: Vault): Promise<string[]> {
  const ids = new Set<string>()
  for (const { value } of await vault.list<CachedBlock>('blocks')) {
    if (value.block?.type === 'collection') {
      noteBlocks([value.block])
      ids.add(value.block.id)
    }
  }
  for (const { id } of await vault.list('meta')) {
    if (id.startsWith(META_PREFIX)) ids.add(id.slice(META_PREFIX.length))
  }
  for (const { id, policy } of knownPolicies()) {
    if (policy === 'always') {
      notePolicy(id, 'always')
      ids.add(id)
    }
  }
  return [...ids].filter((id) => storagePolicyOf(id) !== 'never')
}

/** Passes in flight per database: a second one waits for the first
 *  (two passes at once could write an older copy over a newer one). */
const inFlight = new Map<string, Promise<unknown>>()

function locked<T>(collectionId: string, fn: () => Promise<T>): Promise<T> {
  const run = (inFlight.get(collectionId) ?? Promise.resolve()).catch(() => undefined).then(fn)
  const settled = run.finally(() => {
    if (inFlight.get(collectionId) === settled) inFlight.delete(collectionId)
  })
  inFlight.set(collectionId, settled.catch(() => undefined))
  return run
}

/** One pass over every followed database. Stops at the first network
 *  failure (the next trigger resumes). */
export async function syncAll(ctx: SyncContext): Promise<void> {
  for (const id of await followedCollections(ctx.vault)) {
    try {
      await locked(id, () => syncCollection(ctx, id))
    } catch (err) {
      if (isNetworkFailure(err)) return
      console.warn('[offline] catch-up failed for a database', err)
    }
  }
}

// ----- the engine: when passes run -----

let engine: {
  ctx: SyncContext
  stop: () => void
} | null = null
let running: Promise<void> | null = null
let again = false
const realtimeTimers = new Map<string, ReturnType<typeof setTimeout>>()

function runAll(): void {
  if (!engine || servingFromVault()) return
  if (running) {
    again = true
    return
  }
  running = syncAll(engine.ctx)
    .catch((err: unknown) => console.warn('[offline] catch-up failed', err))
    .finally(() => {
      running = null
      if (again && engine) {
        again = false
        runAll()
      }
    })
}

function runOne(collectionId: string, opts: { forcePrefetch?: boolean } = {}): void {
  if (!engine || servingFromVault()) return
  const ctx = engine.ctx
  void locked(collectionId, async () => (engine?.ctx === ctx ? syncCollection(ctx, collectionId, opts) : null)).catch(
    (err: unknown) => {
      if (!isNetworkFailure(err)) console.warn('[offline] catch-up failed for a database', err)
    },
  )
}

async function onPolicy(vault: Vault, collectionId: string, next: string): Promise<void> {
  notePolicy(collectionId, next as 'always' | 'visited' | 'never')
  if (next === 'never') {
    epochs.set(collectionId, epochOf(collectionId) + 1)
    // Its own records first: a stale copy of the database left in the
    // vault would tell `purgeNever` it is still "visited".
    await forgetCollection(vault, collectionId)
    await purgeNever(vault)
    dropHeldCopies((pageId) => storagePolicyOf(pageId) === 'never')
    await vault.delete('meta', syncMetaKey(collectionId))
    setLastSynced(collectionId, null)
  } else if (next === 'always') {
    runOne(collectionId, { forcePrefetch: true })
  }
}

/** Start keeping `vault` up to date (one engine per tab). */
export function startSync(vault: Vault, transport: SyncTransport = serverTransport): void {
  stopSync()
  const ctx: SyncContext = { vault, transport }
  const offs: Array<() => void> = []
  offs.push(onServerBack(runAll))
  let wasServing = servingFromVault()
  offs.push(
    subscribeServingFromVault(() => {
      const serving = servingFromVault()
      if (wasServing && !serving) runAll()
      wasServing = serving
    }),
  )
  offs.push(
    onPolicyChanged((id, next) => {
      void onPolicy(vault, id, next).catch((err: unknown) => console.warn('[offline] policy change not applied', err))
    }),
  )
  offs.push(
    registerPurgeHandler(async () => {
      await wipeOnSignOut(vault)
      dropHeldCopies(() => true)
      clearLastSynced()
    }),
  )
  if (transport.subscribe) {
    try {
      offs.push(
        transport.subscribe((event) => {
          const id = event.blockType === 'collection' ? event.id : event.collectionId
          if (!id || storagePolicyOf(id) === 'never') return
          clearTimeout(realtimeTimers.get(id))
          realtimeTimers.set(
            id,
            setTimeout(() => {
              realtimeTimers.delete(id)
              void (async () => {
                const followed = await followedCollections(vault)
                if (followed.includes(id)) runOne(id)
              })().catch(() => undefined)
            }, REALTIME_DELAY_MS),
          )
        }),
      )
    } catch (err) {
      console.warn('[offline] realtime catch-up unavailable', err)
    }
  }
  const timer = setInterval(runAll, SYNC_EVERY_MS)
  offs.push(() => clearInterval(timer))
  engine = {
    ctx,
    stop: () => offs.forEach((off) => off()),
  }
  void loadStatus(vault)
  runAll()
}

async function loadStatus(vault: Vault): Promise<void> {
  try {
    for (const { id, value } of await vault.list<SyncRecord>('meta')) {
      if (id.startsWith(META_PREFIX) && value?.syncedAt) setLastSynced(id.slice(META_PREFIX.length), value.syncedAt)
    }
  } catch {
    // Unreadable: Settings shows "not synced yet".
  }
}

export function stopSync(): void {
  engine?.stop()
  engine = null
  again = false
  for (const t of realtimeTimers.values()) clearTimeout(t)
  realtimeTimers.clear()
  clearLastSynced()
}

/** Wire the catch-up to the account's vault (called once, at start). */
export function installSync(): () => void {
  return onVaultActivated((vault) => (vault ? startSync(vault) : stopSync()))
}

/** Test-only. */
export function resetSyncForTests(): void {
  stopSync()
  running = null
  epochs.clear()
  inFlight.clear()
}
