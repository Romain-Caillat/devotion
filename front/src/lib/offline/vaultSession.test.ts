import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

// Replays find no server: what was moved stays where it is.
vi.mock('../api', () => ({
  fetchPage: () => new Promise(() => {}),
  updateBlock: () => new Promise(() => {}),
  pushLiveState: () => Promise.reject(new TypeError('Failed to fetch')),
}))
vi.mock('sonner', () => ({ toast: { warning: vi.fn(), error: vi.fn() } }))

import * as Y from 'yjs'
import { activateAccount, resetVaultSessionForTests, wipeAfterSignOut } from './vaultSession'
import { addKept, listKept, resetKeptForTests } from './kept'
import { listUnsentEdits, queueSave, resetSaveQueueForTests } from '../saveQueue'
import { readOfflineState, resetLiveBodyForTests } from '../liveBody'
import { currentVault, memoryVault, openVault, resetStoreForTests, type Vault } from './store'
import { pendingOps } from './outbox'
import { purgeLocalReadCache, setPolicy } from './policy'
import { storagePolicyOf } from './readCache'

function toBase64(bytes: Uint8Array): string {
  return btoa(String.fromCharCode(...bytes))
}

function seedStepOneCopies(user: string) {
  localStorage.setItem(
    `devotion:kept:${user}`,
    JSON.stringify([{ id: 'k1', kind: 'title', target: 'p9', title: 'Gone', value: 'mine', code: 'NOT_FOUND', at: Date.now() }]),
  )
  localStorage.setItem(
    `devotion:pending-edits:${user}`,
    JSON.stringify({ 'p1:title': { blockId: 'p1', field: 'title', value: 'New', base: '"Old"', at: 1000 } }),
  )
  const doc = new Y.Doc()
  doc.getText('t').insert(0, 'typed offline')
  localStorage.setItem(`devotion:live-doc:${user}:p2`, toBase64(Y.encodeStateAsUpdate(doc)))
  localStorage.setItem(`devotion:live-doc-since:${user}`, JSON.stringify({ p2: 500 }))
}

beforeEach(() => {
  resetVaultSessionForTests()
  resetStoreForTests()
  resetKeptForTests()
  resetSaveQueueForTests()
  resetLiveBodyForTests()
})
afterEach(() => localStorage.clear())

describe('account activation and the one-time move from localStorage', () => {
  it('moves the three step-1 copies into the vault once, and leaves nothing behind', async () => {
    seedStepOneCopies('user-1')
    const vault = memoryVault()
    await activateAccount('user-1', async () => vault)

    expect(Object.keys(localStorage).filter((k) => k.startsWith('devotion:'))).toEqual([])
    expect(listKept().map((v) => v.id)).toEqual(['k1'])
    expect(listUnsentEdits()).toEqual([{ blockId: 'p1', field: 'title', at: 1000 }])
    expect(readOfflineState('p2')).not.toBeNull()

    const outbox = await vault.list('outbox')
    expect(outbox).toHaveLength(1)
    expect(outbox[0]).toMatchObject({
      id: 'setTitle:p1',
      value: { kind: 'setTitle', target: 'p1', payload: { value: 'New' }, base: { title: '"Old"' }, state: 'pending' },
    })
    expect(await vault.get('live_docs', 'p2')).toMatchObject({ pending: true, since: 500 })

    // A later sign-in finds everything in the vault, nothing doubled.
    await activateAccount(null)
    await activateAccount('user-1', async () => vault)
    expect(await vault.list('outbox')).toHaveLength(1)
    expect(await vault.list('kept')).toHaveLength(1)
    expect(listKept()).toHaveLength(1)
  })

  it('writes what happens next through to the account’s vault', async () => {
    const vault = memoryVault()
    await activateAccount('user-1', async () => vault)
    queueSave({ blockId: 'p3', field: 'content', value: [{ text: 'x' }], base: '[]' })
    addKept({ kind: 'cell', target: 'e1', cell: 'Montant', title: '', value: 3, code: 'NOT_FOUND' })
    await vi.waitFor(async () => {
      expect((await vault.list('outbox')).map((r) => r.id)).toEqual(['setBody:p3'])
      expect(await vault.list('kept')).toHaveLength(1)
    })
    expect(currentVault()).toBe(vault)
  })

  it('two accounts on one browser never see each other’s vault', async () => {
    const a = `a-${Date.now()}`
    const b = `b-${Date.now()}`
    const vaultA = await activateAccount(a)
    addKept({ kind: 'title', target: 'p1', title: 'A', value: 'A only', code: 'NOT_FOUND' })
    queueSave({ blockId: 'p1', field: 'title', value: 'A title', base: '""' })
    await vi.waitFor(async () => expect(await vaultA!.list('kept')).toHaveLength(1))

    const vaultB = await activateAccount(b)
    expect(listKept()).toEqual([])
    expect(listUnsentEdits()).toEqual([])
    expect(await vaultB!.list('kept')).toEqual([])
    expect(await vaultB!.list('outbox')).toEqual([])

    // Back to A (next sign-in): everything of A is there.
    await activateAccount(a)
    expect(listKept()).toHaveLength(1)
  })

  it('an explicit sign-out keeps what waits to be sent, and drops what was read', async () => {
    const user = `s-${Date.now()}`
    const vault = (await activateAccount(user)) as Vault
    await vault.put('blocks', 'b1', { block: { id: 'b1' }, cachedAt: 1 })
    queueSave({ blockId: 'p1', field: 'title', value: 'waits', base: '""' })
    await vi.waitFor(async () => expect(await vault.list('outbox')).toHaveLength(1))
    await wipeAfterSignOut(user)
    const reopened = await openVault(user)
    expect(await reopened.list('blocks')).toEqual([])
    expect(await reopened.list('outbox')).toHaveLength(1)
  })

  it('starts the account’s outbox before the vault is ready, and stops it on sign-out', async () => {
    const vault = memoryVault()
    await vault.put('outbox', '1', {
      seq: 1, opId: 'o1', at: new Date().toISOString(), kind: 'trash', target: 'p1', payload: {}, state: 'pending',
    })
    await activateAccount('user-1', async () => vault)
    expect(pendingOps().map((o) => o.target)).toEqual(['p1'])
    await activateAccount(null)
    expect(pendingOps()).toEqual([])
  })

  it('"clear data kept on this device" drops what was read, never what waits', async () => {
    const vault = memoryVault()
    await activateAccount('user-1', async () => vault)
    await vault.put('blocks', 'b1', { block: { id: 'b1' }, cachedAt: 1 })
    await vault.put('queries', 'q1', { data: {}, cachedAt: 1, blockIds: [] })
    queueSave({ blockId: 'p1', field: 'title', value: 'waits', base: '""' })
    await vi.waitFor(async () => expect(await vault.list('outbox')).toHaveLength(1))
    await purgeLocalReadCache()
    expect(await vault.list('blocks')).toEqual([])
    expect(await vault.list('queries')).toEqual([])
    expect(await vault.list('outbox')).toHaveLength(1)
  })

  it('a policy saved on this device wins over the copy read earlier', () => {
    setPolicy('c-saved', 'never', 5)
    expect(storagePolicyOf('c-saved')).toBe('never')
  })
})
