import 'fake-indexeddb/auto'
import { afterEach, describe, expect, it, vi } from 'vitest'

vi.mock('sonner', () => ({ toast: { warning: vi.fn() } }))

import { hydrateKept, keepRefusedCell, resetKeptForTests, setKeptUser } from './kept'
import {
  forgetAccountOnDevice,
  memoryVault,
  openVault,
  resetStoreForTests,
  setStoragePolicyResolver,
  wipeOnSignOut,
  wipeReadCache,
  type Vault,
} from './store'

let n = 0
const freshUser = () => `user-${Date.now()}-${n++}`

/** Every value of every store of the raw database, as text. */
async function rawDump(userId: string): Promise<string> {
  const db: IDBDatabase = await new Promise((resolve, reject) => {
    const r = indexedDB.open(`devotion-${userId}`)
    r.onsuccess = () => resolve(r.result)
    r.onerror = () => reject(r.error)
  })
  const parts: string[] = []
  for (const name of Array.from(db.objectStoreNames)) {
    const values: unknown[] = await new Promise((resolve) => {
      const r = db.transaction(name).objectStore(name).getAll()
      r.onsuccess = () => resolve(r.result)
    })
    for (const v of values) {
      if (v && typeof v === 'object' && 'ct' in v) {
        const { iv, ct } = v as { iv: Uint8Array; ct: ArrayBuffer }
        parts.push(new TextDecoder().decode(iv), new TextDecoder('latin1').decode(new Uint8Array(ct)))
      } else {
        parts.push(String(v))
      }
    }
  }
  db.close()
  return parts.join('\n')
}

afterEach(() => {
  resetStoreForTests()
  resetKeptForTests()
})

describe('vault (IndexedDB)', () => {
  it('seals every value: the raw database holds no clear record', async () => {
    const user = freshUser()
    const vault = await openVault(user)
    const envelope = { v: 1, level: 'secret', alg: 'A256GCM', kv: 1, iv: 'aXY=', ct: 'Y2lwaGVy' }
    await vault.put('blocks', 'entry-1', {
      block: { id: 'entry-1', properties: { title: 'ordinary-sentinel-title', values: { pin: envelope } } },
    })
    await vault.put('outbox', 'setTitle:p1', { payload: { value: 'queued-sentinel' } })
    // A Secret cell refused for good, kept the way the cell editors keep
    // it: they commit the sealed envelope (no preview), never clear text.
    await hydrateKept(user, vault)
    setKeptUser(user)
    expect(
      keepRefusedCell(Object.assign(new Error('gone'), { status: 404, code: 'NOT_FOUND' }), {
        entryId: 'entry-1',
        entryTitle: 'kept-entry-sentinel',
        column: 'PIN',
        value: { ...envelope, ct: 'a2VwdC1jaXBoZXI=' },
      }),
    ).toBe(true)
    await vi.waitFor(async () => expect(await vault.list('kept')).toHaveLength(1))
    const raw = await rawDump(user)
    expect(raw).not.toContain('ordinary-sentinel-title')
    expect(raw).not.toContain('queued-sentinel')
    expect(raw).not.toContain('kept-entry-sentinel')
    // A protected envelope is stored as received, and sealed once more:
    // not even its ciphertext shows in the raw database.
    expect(raw).not.toContain('Y2lwaGVy')
    expect(raw).not.toContain('a2VwdC1jaXBoZXI=')
    expect(await vault.get('blocks', 'entry-1')).toEqual({
      block: { id: 'entry-1', properties: { title: 'ordinary-sentinel-title', values: { pin: envelope } } },
    })
  })

  it('keeps byte arrays (page bodies) intact', async () => {
    const vault = await openVault(freshUser())
    await vault.put('live_docs', 'p1', { state: new Uint8Array([1, 2, 250]), pending: true })
    const back = await vault.get<{ state: Uint8Array }>('live_docs', 'p1')
    expect(Array.from(back!.state)).toEqual([1, 2, 250])
  })

  it('reopens with the same key: records written earlier still open', async () => {
    const user = freshUser()
    await (await openVault(user)).put('kept', 'k1', { value: 'mine' })
    const again = await openVault(user)
    expect(await again.get('kept', 'k1')).toEqual({ value: 'mine' })
  })

  it('never lets one account read another account’s vault', async () => {
    const a = await openVault(freshUser())
    const bId = freshUser()
    const b = await openVault(bId)
    await a.put('blocks', 'shared-id', { block: { title: 'A only' } })
    expect(await b.get('blocks', 'shared-id')).toBeUndefined()
    expect(await b.list('blocks')).toEqual([])
    expect(await rawDump(bId)).not.toContain('A only')
  })

  it('sign-out drops what was read and keeps what waits, and the key', async () => {
    const user = freshUser()
    const vault = await openVault(user)
    await vault.put('blocks', 'b1', { x: 1 })
    await vault.put('queries', 'q1', { data: 1, blockIds: [] })
    await vault.put('meta', 'cursor', { at: 1 })
    await vault.put('outbox', 'setTitle:p', { v: 'waits' })
    await vault.put('kept', 'k', { v: 'kept' })
    await vault.put('live_docs', 'held', { state: new Uint8Array([1]), pending: false })
    await vault.put('live_docs', 'pending', { state: new Uint8Array([2]), pending: true })
    await wipeOnSignOut(vault)
    expect(await vault.list('blocks')).toEqual([])
    expect(await vault.list('queries')).toEqual([])
    expect(await vault.list('meta')).toEqual([])
    expect((await vault.list('live_docs')).map((d) => d.id)).toEqual(['pending'])
    // Reopened (next sign-in): the cache key survived, so what waits opens.
    const again = await openVault(user)
    expect(await again.get('outbox', 'setTitle:p')).toEqual({ v: 'waits' })
    expect(await again.get('kept', 'k')).toEqual({ v: 'kept' })
  })

  it('a refused refresh drops the read cache only', async () => {
    const vault = await openVault(freshUser())
    await vault.put('blocks', 'b1', { x: 1 })
    await vault.put('live_docs', 'held', { state: new Uint8Array([1]), pending: false })
    await vault.put('outbox', 'o', { v: 1 })
    await wipeReadCache(vault)
    expect(await vault.list('blocks')).toEqual([])
    expect(await vault.list('live_docs')).toHaveLength(1)
    expect(await vault.list('outbox')).toHaveLength(1)
  })

  it('an explicit revocation drops everything', async () => {
    const user = freshUser()
    const vault = await openVault(user)
    await vault.put('outbox', 'o', { v: 'waits' })
    ;(vault as unknown as { close: () => void }).close()
    await forgetAccountOnDevice(user)
    const again = await openVault(user)
    expect(await again.list('outbox')).toEqual([])
  })
})

describe('policy chokepoint', () => {
  const check = async (vault: Vault) => {
    setStoragePolicyResolver((id) => (id.startsWith('never') ? 'never' : 'visited'))
    await vault.put('blocks', 'never-1', { x: 1 })
    await vault.put('blocks', 'ok-1', { x: 1 })
    await vault.put('queries', 'q-never', { data: 1, blockIds: ['ok-1', 'never-2'] })
    await vault.put('queries', 'q-ok', { data: 1, blockIds: ['ok-1'] })
    await vault.put('live_docs', 'never-3', { state: new Uint8Array([1]), pending: false })
    await vault.put('live_docs', 'never-4', { state: new Uint8Array([1]), pending: true })
    expect((await vault.list('blocks')).map((r) => r.id)).toEqual(['ok-1'])
    expect((await vault.list('queries')).map((r) => r.id)).toEqual(['q-ok'])
    // An unsent body is work waiting for the server, never dropped.
    expect((await vault.list('live_docs')).map((r) => r.id)).toEqual(['never-4'])
  }
  it('refuses a "never" block in IndexedDB', async () => check(await openVault(freshUser())))
  it('refuses a "never" block in memory', async () => check(memoryVault()))
})
