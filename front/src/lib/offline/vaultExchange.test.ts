import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { Client, fetchExchange, gql } from '@urql/core'
import { vaultExchange } from './vaultExchange'
import { memoryVault, resetStoreForTests, setCurrentVault, setVaultReady, type Vault } from './store'
import { noteBlocks, resetReadCacheForTests, servedFromVaultAt, setOfflineSession } from './readCache'
import { resetConnectivityForTests } from './connectivity'
import type { Block } from '../types'

const BLOCK = gql`
  query Block($id: ID!) {
    block(id: $id) {
      id
      type
      parentId
      properties
    }
  }
`
const ENTRIES = gql`
  query CollectionEntries($collectionId: ID!) {
    collectionEntries(collectionId: $collectionId) {
      id
      type
      parentId
      properties
    }
  }
`

const block = (id: string, extra: Partial<Block> = {}) => ({
  id,
  type: 'page',
  parentId: null,
  properties: { title: `title of ${id}` },
  ...extra,
})

let vault: Vault
let fetchMock: ReturnType<typeof vi.fn>
let skip = false

function client() {
  return new Client({
    url: 'http://test/api/graphql',
    preferGetMethod: false,
    fetch: fetchMock as unknown as typeof fetch,
    exchanges: [vaultExchange({ skip: () => skip }), fetchExchange],
  })
}

function answer(data: unknown) {
  fetchMock.mockResolvedValueOnce(
    new Response(JSON.stringify({ data }), { status: 200, headers: { 'Content-Type': 'application/json' } }),
  )
}

beforeEach(() => {
  resetStoreForTests()
  resetReadCacheForTests()
  resetConnectivityForTests()
  vault = memoryVault()
  setCurrentVault(vault)
  setVaultReady(Promise.resolve(vault))
  fetchMock = vi.fn()
  skip = false
})
afterEach(() => setOfflineSession(false))

describe('vaultExchange', () => {
  it('keeps an online read, then answers it offline without the network', async () => {
    const c = client()
    answer({ block: block('p1') })
    const online = await c.query(BLOCK, { id: 'p1' }, { requestPolicy: 'network-only' }).toPromise()
    expect(online.data.block.properties.title).toBe('title of p1')
    await vi.waitFor(async () => expect(await vault.list('queries')).toHaveLength(1))
    expect(await vault.get('blocks', 'p1')).toMatchObject({ block: { id: 'p1' } })
    expect(servedFromVaultAt('p1')).toBeNull()

    setOfflineSession(true)
    const offline = await c.query(BLOCK, { id: 'p1' }, { requestPolicy: 'network-only' }).toPromise()
    expect(fetchMock).toHaveBeenCalledTimes(1)
    expect(offline.error).toBeUndefined()
    expect(offline.data.block.properties.title).toBe('title of p1')
    // The screen can say "version du …".
    expect(servedFromVaultAt('p1')).toEqual(expect.any(Number))
  })

  it('answers OFFLINE_UNAVAILABLE for what was never read here', async () => {
    setOfflineSession(true)
    const r = await client().query(BLOCK, { id: 'never-read' }, { requestPolicy: 'network-only' }).toPromise()
    expect(fetchMock).not.toHaveBeenCalled()
    expect(r.error?.graphQLErrors[0].extensions.code).toBe('OFFLINE_UNAVAILABLE')
  })

  it('stands in for a network failure while online', async () => {
    const c = client()
    answer({ block: block('p2') })
    await c.query(BLOCK, { id: 'p2' }, { requestPolicy: 'network-only' }).toPromise()
    await vi.waitFor(async () => expect(await vault.list('queries')).toHaveLength(1))
    fetchMock.mockRejectedValueOnce(new TypeError('Failed to fetch'))
    const r = await c.query(BLOCK, { id: 'p2' }, { requestPolicy: 'network-only' }).toPromise()
    expect(r.error).toBeUndefined()
    expect(r.data.block.id).toBe('p2')
  })

  it('never covers a refusal with the kept copy (a revoked wall goes blank)', async () => {
    const c = client()
    answer({ block: block('p3') })
    await c.query(BLOCK, { id: 'p3' }, { requestPolicy: 'network-only' }).toPromise()
    await vi.waitFor(async () => expect(await vault.list('queries')).toHaveLength(1))
    fetchMock.mockResolvedValueOnce(
      new Response(JSON.stringify({ error: { code: 'INVALID_DEVICE_TOKEN' } }), {
        status: 401,
        headers: { 'Content-Type': 'application/json' },
      }),
    )
    const r = await c.query(BLOCK, { id: 'p3' }, { requestPolicy: 'network-only' }).toPromise()
    expect(r.data?.block).toBeUndefined()
    expect(r.error).toBeDefined()
  })

  it('never stores a database marked "never stored", nor its entries', async () => {
    noteBlocks([block('c1', { type: 'collection', properties: { offline: 'never' } }) as Block])
    const c = client()
    answer({ collectionEntries: [block('e1', { parentId: 'c1' }), block('e2', { parentId: 'c1' })] })
    const online = await c.query(ENTRIES, { collectionId: 'c1' }, { requestPolicy: 'network-only' }).toPromise()
    expect(online.data.collectionEntries).toHaveLength(2)
    await new Promise((r) => setTimeout(r, 20))
    expect(await vault.list('queries')).toEqual([])
    expect(await vault.list('blocks')).toEqual([])

    setOfflineSession(true)
    const offline = await c.query(ENTRIES, { collectionId: 'c1' }, { requestPolicy: 'network-only' }).toPromise()
    expect(offline.error?.graphQLErrors[0].extensions.code).toBe('OFFLINE_UNAVAILABLE')
  })

  it('keeps nothing for a guest link', async () => {
    skip = true
    answer({ block: block('g1') })
    await client().query(BLOCK, { id: 'g1' }, { requestPolicy: 'network-only' }).toPromise()
    await new Promise((r) => setTimeout(r, 20))
    expect(await vault.list('queries')).toEqual([])
  })
})
