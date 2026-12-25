import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { Client, cacheExchange, fetchExchange } from '@urql/core'
import { ApiError, filteredEntriesVariables } from '../api'
import { FILTERED_COLLECTION_ENTRIES_QUERY } from '../queries'
import { parseViewConfig, type Block } from '../types'
import type { BlockChangeEvent } from '../useBlockChangeSubscription'
import { resetConnectivityForTests } from './connectivity'
import { rememberCollections, resetPoliciesForTests, setPolicy } from './policy'
import { keptBlock, resetReadCacheForTests, setOfflineSession, type CachedQuery } from './readCache'
import { memoryVault, resetStoreForTests, setCurrentVault, setVaultReady, type Vault } from './store'
import {
  RECONCILE_EVERY_MS,
  lastSyncedAt,
  resetSyncForTests,
  startSync,
  syncAll,
  syncMetaKey,
  type ChangeCursor,
  type SyncTransport,
} from './sync'
import { vaultExchange } from './vaultExchange'

// ----- a fake server shared by two devices of one account -----

const iso = (s: number) => new Date(s * 1000).toISOString()

function block(id: string, extra: Partial<Block> = {}): Block {
  return {
    id,
    type: 'page',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: id },
    alive: true,
    createdBy: 'u1',
    updatedBy: 'u1',
    createdAt: iso(1),
    updatedAt: iso(1),
    ...extra,
  } as Block
}

class FakeServer {
  blocks = new Map<string, Block>()
  clock = 100
  listeners = new Set<(e: BlockChangeEvent) => void>()
  calls: string[] = []

  write(b: Block) {
    this.clock += 1
    const prev = this.blocks.get(b.id)
    const next = { ...b, version: (prev?.version ?? 0) + 1, updatedAt: iso(this.clock) }
    this.blocks.set(b.id, next)
    const collectionId = next.type === 'collection' ? null : next.parentId
    this.listeners.forEach((l) =>
      l({ id: next.id, eventType: prev ? 'UPDATE' : 'INSERT', blockType: next.type, parentId: next.parentId, collectionId }),
    )
    return next
  }
  edit(id: string, properties: Record<string, unknown>) {
    const b = this.blocks.get(id)!
    return this.write({ ...b, properties: { ...b.properties, ...properties } })
  }
  trash(id: string) {
    return this.write({ ...this.blocks.get(id)!, alive: false })
  }
  hardDelete(id: string) {
    this.blocks.delete(id)
  }

  private readable(id: string): Block {
    const b = this.blocks.get(id)
    if (!b || !b.alive) throw new ApiError('Block not found', 'NOT_FOUND')
    return b
  }
  private entries(collectionId: string, variables: Record<string, unknown>): Block[] {
    const filters = (variables.filters as Array<{ property: string; value: unknown }> | undefined) ?? []
    return [...this.blocks.values()]
      .filter((b) => b.parentId === collectionId && b.type === 'page' && b.alive)
      .filter((b) => filters.every((f) => (b.properties as Record<string, unknown>)[f.property] === f.value))
      .sort((a, b) => a.sortOrder - b.sortOrder)
  }

  changedSince(collectionId: string, after: ChangeCursor | null) {
    this.readable(collectionId)
    this.calls.push(`changedSince:${collectionId}`)
    const key = (b: Block) => `${b.updatedAt}|${b.id}`
    const from = after ? `${after.updatedAt}|${after.id}` : ''
    const rows = [...this.blocks.values()]
      .filter((b) => b.parentId === collectionId && (b.type === 'page' || b.type === 'collection-view'))
      .filter((b) => key(b) > from)
      .sort((a, b) => (key(a) < key(b) ? -1 : 1))
    const limit = 2
    const page = rows.slice(0, limit)
    const last = page.at(-1)
    const cursor = last ? { updatedAt: last.updatedAt, id: last.id } : after
    return {
      blocks: page,
      nextCursor: rows.length > limit ? cursor : null,
      resumeFrom: cursor,
    }
  }
  entryIds(collectionId: string) {
    this.readable(collectionId)
    this.calls.push(`entryIds:${collectionId}`)
    return [...this.blocks.values()].filter((b) => b.parentId === collectionId && b.type === 'page' && b.alive).map((b) => b.id)
  }
  answer(name: string, variables: Record<string, unknown>): unknown {
    this.calls.push(name)
    const collectionId = variables.collectionId as string
    switch (name) {
      case 'Block':
        return { block: this.readable(variables.id as string) }
      case 'CollectionViews':
        this.readable(collectionId)
        return {
          collectionViews: [...this.blocks.values()].filter(
            (b) => b.parentId === collectionId && b.type === 'collection-view' && b.alive,
          ),
        }
      case 'CollectionEntries':
      case 'FilteredCollectionEntries':
        this.readable(collectionId)
        return { collectionEntries: this.entries(collectionId, variables) }
      default:
        throw new Error(`unexpected read ${name}`)
    }
  }

  transport(): SyncTransport {
    return {
      changedSince: async (id, after) => this.changedSince(id, after),
      entryIds: async (id) => this.entryIds(id),
      query: async (r) => this.answer(r.name, (r.variables ?? {}) as Record<string, unknown>),
      page: async (id) => this.readable(id),
      subscribe: (cb) => {
        this.listeners.add(cb)
        return () => this.listeners.delete(cb)
      },
    }
  }

  /** The screens' GraphQL client of one device, through its vaultExchange. */
  client(): Client {
    const fetchImpl = async (_url: RequestInfo | URL, init?: RequestInit) => {
      const body = JSON.parse(String(init?.body)) as { operationName?: string; query: string; variables?: Record<string, unknown> }
      const name = body.operationName ?? /query\s+(\w+)/.exec(body.query)![1]
      try {
        const data = this.answer(name, body.variables ?? {})
        return new Response(JSON.stringify({ data }), { status: 200, headers: { 'Content-Type': 'application/json' } })
      } catch (err) {
        const code = (err as ApiError).code ?? 'ERR'
        return new Response(JSON.stringify({ data: null, errors: [{ message: 'nope', extensions: { code } }] }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        })
      }
    }
    return new Client({
      url: 'http://test/api/graphql',
      preferGetMethod: false,
      fetch: fetchImpl as unknown as typeof fetch,
      exchanges: [cacheExchange, vaultExchange({ skip: () => false }), fetchExchange],
    })
  }
}

// ----- two devices -----

const C = 'c1'
let server: FakeServer
let now = 1_000_000

function useDevice(vault: Vault) {
  setCurrentVault(vault)
  setVaultReady(Promise.resolve(vault))
}

/** What a table view of `view` reads, as the screen sends it. */
function viewRead(client: Client, view: Block) {
  const variables = filteredEntriesVariables(C, parseViewConfig(view.properties))
  return client.query(FILTERED_COLLECTION_ENTRIES_QUERY, variables, { requestPolicy: 'network-only' }).toPromise()
}

async function titlesShown(client: Client, view: Block): Promise<string[]> {
  const r = await viewRead(client, view)
  expect(r.error).toBeUndefined()
  return (r.data.collectionEntries as Block[]).map((b) => String(b.properties.title))
}

/** A read is kept in the background: wait until `vault` holds `answers`. */
async function settle(vault: Vault, answers: number) {
  await vi.waitFor(async () => expect(await vault.list('queries')).toHaveLength(answers))
}

beforeEach(() => {
  resetStoreForTests()
  resetReadCacheForTests()
  resetPoliciesForTests()
  resetConnectivityForTests()
  resetSyncForTests()
  server = new FakeServer()
  now = 1_000_000
  server.write(block(C, { type: 'collection', properties: { title: 'Budget' } }))
  server.write(block('v-all', { type: 'collection-view', parentId: C, properties: { title: 'All' } }))
  server.write(
    block('v-done', {
      type: 'collection-view',
      parentId: C,
      properties: {
        title: 'Done',
        filters: [{ property: 'status', operator: 'equals', value: 'done' }],
      },
    }),
  )
  server.write(block('e1', { parentId: C, sortOrder: 1, properties: { title: 'Rent', status: 'done' } }))
  server.write(block('e2', { parentId: C, sortOrder: 2, properties: { title: 'Food', status: 'todo' } }))
})

afterEach(() => {
  setOfflineSession(false)
  resetSyncForTests()
})

describe('sync between two devices (platform/work-offline)', () => {
  it('pulls what another device changed into this vault, so offline reads show it', async () => {
    const vaultA = memoryVault()
    const vaultB = memoryVault()
    const clientA = server.client()
    const clientB = server.client()
    const views = server.answer('CollectionViews', { collectionId: C }) as { collectionViews: Block[] }
    const [all, done] = views.collectionViews
    const doneVariables = filteredEntriesVariables(C, parseViewConfig(done.properties))
    // Sanity: the fake reads the filter where the view keeps it.
    expect(doneVariables.filters).toHaveLength(1)

    // A opens the database online: kept on A.
    useDevice(vaultA)
    await vaultA.put('blocks', C, { block: server.blocks.get(C), cachedAt: now })
    expect(await titlesShown(clientA, all)).toEqual(['Rent', 'Food'])
    expect(await titlesShown(clientA, done)).toEqual(['Rent'])
    await settle(vaultA, 2)
    const ctxA = { vault: vaultA, transport: server.transport(), now: () => now }
    await syncAll(ctxA)

    // A goes offline. B, online, edits a cell, creates an entry, trashes one.
    useDevice(vaultB)
    await titlesShown(clientB, all)
    await settle(vaultB, 1)
    server.edit('e1', { title: 'Rent (paid)' })
    server.write(block('e3', { parentId: C, sortOrder: 3, properties: { title: 'Gym', status: 'todo' } }))
    server.trash('e2')
    await syncAll({ vault: vaultB, transport: server.transport(), now: () => now })

    // A comes back: one pass catches up.
    now += 60_000
    useDevice(vaultA)
    await syncAll(ctxA)
    expect(lastSyncedAt(C)).toBe(now)

    // A goes offline again: what it reads is the catch-up.
    setOfflineSession(true)
    expect(await titlesShown(clientA, all)).toEqual(['Rent (paid)', 'Gym'])
    // Filters stay the server's: the new "todo" entry is not in "Done".
    expect(await titlesShown(clientA, done)).toEqual(['Rent (paid)'])
    expect((await keptBlock('e3'))?.block.properties.title).toBe('Gym')
    expect(await keptBlock('e2')).toBeUndefined()
    setOfflineSession(false)

    // An entry deleted for good (or no longer readable) is not in the
    // delta: the daily reconcile removes it.
    server.hardDelete('e3')
    now += 60_000
    await syncAll(ctxA)
    expect(await vaultA.get('blocks', 'e3')).toBeDefined()
    now += RECONCILE_EVERY_MS
    await syncAll(ctxA)
    expect(await vaultA.get('blocks', 'e3')).toBeUndefined()
    setOfflineSession(true)
    expect(await titlesShown(clientA, all)).toEqual(['Rent (paid)'])
  })

  it('resumes from its stored point rather than reading everything again', async () => {
    const vault = memoryVault()
    await vault.put('blocks', C, { block: server.blocks.get(C), cachedAt: now })
    const ctx = { vault, transport: server.transport(), now: () => now }
    await syncAll(ctx)
    const first = await vault.get<{ cursor: ChangeCursor }>('meta', syncMetaKey(C))
    expect(first?.cursor?.id).toBe('e2')
    server.edit('e2', { title: 'Food!' })
    const spy = vi.spyOn(server, 'changedSince')
    await syncAll(ctx)
    expect(spy.mock.calls[0][1]).toEqual(first!.cursor)
    expect(((await vault.get<{ block: Block }>('blocks', 'e2'))!.block.properties.title)).toBe('Food!')
  })

  it('downloads an "always" database never opened here, readable offline', async () => {
    const vault = memoryVault()
    useDevice(vault)
    const client = server.client()
    rememberCollections([server.edit(C, { offline: 'always' })])
    await syncAll({ vault, transport: server.transport(), now: () => now })
    const views = server.answer('CollectionViews', { collectionId: C }) as { collectionViews: Block[] }
    setOfflineSession(true)
    expect(await titlesShown(client, views.collectionViews[0])).toEqual(['Rent', 'Food'])
    expect(await titlesShown(client, views.collectionViews[1])).toEqual(['Rent'])
    expect((await keptBlock('e1'))?.block.properties.title).toBe('Rent')
  })

  it('switching to "never" purges the database at once; to "always" downloads it', async () => {
    const vault = memoryVault()
    useDevice(vault)
    const client = server.client()
    rememberCollections([server.blocks.get(C)!])
    await vault.put('blocks', C, { block: server.blocks.get(C), cachedAt: now })
    const all = server.blocks.get('v-all')!
    await titlesShown(client, all)
    await settle(vault, 1)
    startSync(vault, server.transport())
    await vi.waitFor(async () => expect(await vault.get('meta', syncMetaKey(C))).toBeDefined())
    // A page body waiting for the server is never purged.
    await vault.put('live_docs', 'e1', { state: new Uint8Array([1]), pending: true, since: 1, savedAt: 1 })
    await vault.put('live_docs', 'e2', { state: new Uint8Array([2]), pending: false, since: null, savedAt: 1 })

    // Saved on the server first, as `saveOfflinePolicy` does.
    setPolicy(C, 'never', server.edit(C, { offline: 'never' }).version)
    await vi.waitFor(async () => expect(await vault.list('blocks')).toEqual([]))
    expect(await vault.list('queries')).toEqual([])
    expect(await vault.get('meta', syncMetaKey(C))).toBeUndefined()
    expect(await vault.get('live_docs', 'e1')).toBeDefined()
    expect(await vault.get('live_docs', 'e2')).toBeUndefined()

    setPolicy(C, 'always', server.edit(C, { offline: 'always' }).version)
    await vi.waitFor(async () => {
      const kept = await vault.list<CachedQuery>('queries')
      expect(kept.some((q) => q.value.request?.name === 'CollectionViews')).toBe(true)
    })
    expect(await vault.get('blocks', 'e1')).toBeDefined()
  })

  it('keeps the vault copy fresh from realtime changes while online', async () => {
    const vault = memoryVault()
    useDevice(vault)
    const client = server.client()
    await vault.put('blocks', C, { block: server.blocks.get(C), cachedAt: now })
    const all = server.blocks.get('v-all')!
    await titlesShown(client, all)
    await settle(vault, 1)
    startSync(vault, server.transport())
    await vi.waitFor(async () => expect(await vault.get('meta', syncMetaKey(C))).toBeDefined())

    // Another device edits while this one is online.
    server.edit('e2', { title: 'Groceries' })
    await vi.waitFor(
      async () => expect((await vault.get<{ block: Block }>('blocks', 'e2'))?.block.properties.title).toBe('Groceries'),
      { timeout: 3_000 },
    )
    // Going offline right after shows the latest.
    await vi.waitFor(async () => {
      setOfflineSession(true)
      try {
        expect(await titlesShown(client, all)).toEqual(['Rent', 'Groceries'])
      } finally {
        setOfflineSession(false)
      }
    })
  })

  it('forgets a database that is gone or no longer readable', async () => {
    const vault = memoryVault()
    await vault.put('blocks', C, { block: server.blocks.get(C), cachedAt: now })
    const ctx = { vault, transport: server.transport(), now: () => now }
    await syncAll(ctx)
    expect(await vault.get('blocks', 'e1')).toBeDefined()
    server.trash(C)
    await syncAll(ctx)
    expect(await vault.get('blocks', 'e1')).toBeUndefined()
    expect(await vault.get('blocks', C)).toBeUndefined()
    expect(await vault.get('meta', syncMetaKey(C))).toBeUndefined()
  })
})
