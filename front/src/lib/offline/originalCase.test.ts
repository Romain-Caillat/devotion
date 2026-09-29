/**
 * platform/work-offline — "Le cas d'origine", automated: offline, one
 * entry created, one cell changed and one paragraph added to a page
 * already opened here; the app reloads still offline (vault reopened,
 * outbox restarted): all three are still waiting and still shown; back
 * online, the server receives each exactly once, even when the answer
 * to the create is lost and it is sent again.
 */
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

vi.mock('sonner', () => ({ toast: { error: vi.fn(), warning: vi.fn(), success: vi.fn() } }))

import * as Y from 'yjs'
import { listCollectionEntries } from '../api'
import type { Block } from '../types'
import { memoryVault, resetStoreForTests, type Vault } from './store'
import { activateAccount, resetVaultSessionForTests } from './vaultSession'
import { reportServerAnswer, reportServerUnreachable, resetConnectivityForTests } from './connectivity'
import { resetReadCacheForTests, setOfflineSession } from './readCache'
import { flush, pendingOps } from './outbox'
import { listKept, resetKeptForTests } from './kept'
import { resetSaveQueueForTests } from '../saveQueue'
import { readOfflineState, resetLiveBodyForTests, storeHeldState, storeOfflineState } from '../liveBody'
import { listUnsentChanges } from '../unsentChanges'
import { createEntryIn, createPageIn, saveEntryValues } from '@/features/offline/writes'
import { queueSave, serializeField } from '../saveQueue'

const collection: Block = {
  id: 'c1',
  type: 'collection',
  parentId: null,
  sortOrder: 0,
  version: 1,
  properties: {
    title: 'Factures',
    schema: [
      { name: 'Titre', type: 'text' },
      { name: 'Montant', type: 'number' },
    ],
  },
  encryptionTier: 0,
  alive: true,
  createdBy: null,
  updatedBy: null,
  createdAt: '2026-09-01T00:00:00Z',
  updatedAt: '2026-09-01T00:00:00Z',
}

const e1: Block = { ...collection, id: 'e1', type: 'page', parentId: 'c1', properties: { title: 'Loyer', values: { Montant: 800 } } }

// ----- a small fake server -----

let online = true
let loseNextCreateAnswer = false
const server = {
  entries: new Map<string, Block>([['e1', e1]]),
  createAttempts: 0,
  created: [] as string[],
  cellWrites: [] as Array<Record<string, unknown>>,
  bodyPushes: 0,
  log: [] as string[],
  pages: new Set<string>(),
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } })
}

async function fakeFetch(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
  if (!online) throw new TypeError('Failed to fetch')
  const url = String(input).replace(/^\/api/, '')
  const method = init?.method ?? 'GET'
  const body = typeof init?.body === 'string' ? (JSON.parse(init.body) as Record<string, unknown>) : undefined
  if (url === '/health') return new Response('ok')
  if (url === '/graphql' && body?.operationName === 'CollectionEntries') {
    return json({ data: { collectionEntries: [...server.entries.values()].filter((b) => b.parentId === 'c1') } })
  }
  const create = url.match(/^\/blocks\/([^/]+)\/entries$/)
  if (create && method === 'POST') {
    server.createAttempts++
    const id = String(body?.id)
    if (!server.entries.has(id)) {
      server.created.push(id)
      server.entries.set(id, { ...e1, id, properties: { title: body?.title, values: body?.values ?? {} } })
    }
    // Idempotent: a resend with the same id answers the same entry.
    if (loseNextCreateAnswer) {
      loseNextCreateAnswer = false
      throw new TypeError('Failed to fetch')
    }
    return json({ data: server.entries.get(id) })
  }
  const values = url.match(/^\/blocks\/([^/]+)\/values$/)
  if (values && method === 'PATCH') {
    server.cellWrites.push({ id: values[1], ...(body ?? {}) })
    const entry = server.entries.get(values[1])!
    const next = { ...entry, properties: { ...entry.properties, values: { ...(entry.properties.values as object), ...(body?.values as object) } } }
    server.entries.set(values[1], next)
    return json({ data: next, superseded: [] })
  }
  if (url === '/blocks/pages' && method === 'POST') {
    const id = String(body?.id)
    server.log.push(`create ${id}`)
    server.pages.add(id)
    return json({ data: { ...e1, id, parentId: null, properties: {} } })
  }
  const patch = url.match(/^\/blocks\/([^/]+)$/)
  if (patch && method === 'GET' && server.pages.has(patch[1])) {
    return json({ data: { ...e1, id: patch[1], parentId: null, properties: { title: '' } } })
  }
  if (patch && method === 'PATCH') {
    server.log.push(`title ${patch[1]}`)
    if (!server.pages.has(patch[1])) return json({ error: { code: 'NOT_FOUND', message: 'gone' } }, 404)
    return json({ data: { ...e1, id: patch[1], properties: (body?.properties as object) ?? {} }, superseded: [] })
  }
  if (url === '/blocks/p1/live-state' && method === 'POST') {
    server.bodyPushes++
    return new Response(null, { status: 204 })
  }
  return json({ error: { code: 'NOT_FOUND', message: url } }, 404)
}

function resetModules() {
  resetVaultSessionForTests()
  resetKeptForTests()
  resetSaveQueueForTests()
  resetLiveBodyForTests()
}

describe('le cas d’origine (platform/work-offline)', () => {
  let vault: Vault

  beforeEach(() => {
    online = true
    loseNextCreateAnswer = false
    server.entries = new Map([['e1', e1]])
    server.createAttempts = 0
    server.created = []
    server.cellWrites = []
    server.bodyPushes = 0
    server.log = []
    server.pages = new Set()
    resetStoreForTests()
    resetReadCacheForTests()
    resetConnectivityForTests()
    resetModules()
    vi.stubGlobal('fetch', vi.fn(fakeFetch))
    vault = memoryVault()
  })

  afterEach(() => {
    setOfflineSession(false)
    resetModules()
    resetConnectivityForTests()
    vi.unstubAllGlobals()
  })

  it('three offline changes survive a reload and reach the server once each', async () => {
    await activateAccount('u1', async () => vault)
    // Online visit: the database is read (and kept), the page opened.
    expect((await listCollectionEntries('c1')).map((b) => b.id)).toEqual(['e1'])
    const page = new Y.Doc()
    page.getText('t').insert(0, 'Déjà là.')
    storeHeldState('p1', page)

    // The network goes.
    online = false
    reportServerUnreachable()
    const created = await createEntryIn(collection, { title: 'Facture EDF', values: { Montant: 42 } })
    await saveEntryValues(e1, { Montant: 820 }, { collection })
    page.getText('t').insert(page.getText('t').length, ' Un paragraphe ajouté hors ligne.')
    storeOfflineState('p1', page)
    await vi.waitFor(async () => expect(await vault.get('live_docs', 'p1')).toMatchObject({ pending: true }))

    // Closed and reopened, still offline.
    resetModules()
    setOfflineSession(true)
    await activateAccount('u1', async () => vault)
    expect(pendingOps().map((o) => o.kind)).toEqual(['createEntry', 'setCells'])
    expect(listUnsentChanges().map((c) => c.kind).sort()).toEqual(['body', 'createEntry', 'setCells'])
    expect(readOfflineState('p1')).not.toBeNull()
    const shown = await listCollectionEntries('c1')
    expect(shown.map((b) => [b.id, (b.properties.values as Record<string, unknown>).Montant])).toEqual([
      ['e1', 820],
      [created.id, 42],
    ])

    // The network is back; the answer to the create gets lost once.
    // Its resend waits for the outbox's real 1 s backoff: leave room for
    // a loaded CI runner.
    online = true
    loseNextCreateAnswer = true
    setOfflineSession(false)
    reportServerAnswer(200)
    await vi.waitFor(
      () => {
        expect(pendingOps()).toEqual([])
        expect(server.bodyPushes).toBe(1)
      },
      { timeout: 15_000 },
    )
    await flush()

    expect(server.createAttempts).toBe(2)
    expect(server.created).toEqual([created.id])
    expect(server.cellWrites).toEqual([{ id: 'e1', values: { Montant: 820 }, base: { Montant: 800 } }])
    expect(server.bodyPushes).toBe(1)
    expect(listKept()).toEqual([])
    expect(listUnsentChanges()).toEqual([])
  }, 30_000)
  it('a page created offline and titled, reopened online: created first, title kept on it', async () => {
    await activateAccount('u1', async () => vault)
    online = false
    reportServerUnreachable()
    const page = await createPageIn()
    queueSave({ blockId: page.id, field: 'title', value: 'Courses', base: serializeField('title', '') }, { delay: 0 })
    await vi.waitFor(async () => expect(await vault.get('outbox', `setTitle:${page.id}`)).toBeDefined())

    // Closed, reopened with the network back.
    resetModules()
    online = true
    reportServerAnswer(200)
    await activateAccount('u1', async () => vault)
    await vi.waitFor(() => expect(server.log).toEqual([`create ${page.id}`, `title ${page.id}`]), { timeout: 4_000 })
    expect(listKept()).toEqual([])
  })
})
