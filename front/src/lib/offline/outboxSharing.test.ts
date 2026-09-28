import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

vi.mock('sonner', () => ({ toast: { error: vi.fn(), warning: vi.fn(), success: vi.fn() } }))

import { pendingOps, startOutbox, stopOutbox, flush, type OutboxOp } from './outbox'
import { memoryVault, type Vault } from './store'
import { resetKeptForTests, setKeptUser } from './kept'
import { resetConnectivityForTests } from './connectivity'
import {
  editToRecord,
  hydrateSaveQueue,
  outboxIdOf,
  resetSaveQueueForTests,
  storedEditsForTests,
} from '../saveQueue'

/** The outbox engine and the save queue share the vault's `outbox`
 *  store: neither may read, send or delete the other's records. */
describe('outbox store shared with the save queue', () => {
  let vault: Vault
  let calls: string[]

  const ownOp: OutboxOp = {
    seq: 1,
    opId: 'op-1',
    at: '2026-09-28T08:00:00.000Z',
    kind: 'setTitle',
    target: 'page-a',
    payload: { title: 'From the outbox' },
    state: 'pending',
  }

  beforeEach(async () => {
    calls = []
    resetKeptForTests()
    resetSaveQueueForTests()
    resetConnectivityForTests()
    setKeptUser('u1')
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        calls.push(`${init?.method ?? 'GET'} ${String(input)}`)
        return new Response('{"data":{}}', { status: 500, headers: { 'content-type': 'application/json' } })
      }),
    )
    vault = memoryVault()
    await vault.put('outbox', String(ownOp.seq), ownOp)
    await vault.put(
      'outbox',
      outboxIdOf('page-b', 'title'),
      editToRecord({ blockId: 'page-b', field: 'title', value: 'From the save queue', base: '""', at: Date.now() }),
    )
  })

  afterEach(() => {
    stopOutbox()
    vi.unstubAllGlobals()
  })

  it('startOutbox loads and sends only its own ops', async () => {
    await startOutbox(vault)
    expect(pendingOps().map((o) => o.target)).toEqual(['page-a'])
    await flush()
    expect(calls.some((c) => c.includes('page-b'))).toBe(false)
    // The save queue's record is left alone.
    expect(await vault.get('outbox', outboxIdOf('page-b', 'title'))).toBeDefined()
  })

  it('the save queue hydrates only its own records', async () => {
    await hydrateSaveQueue('u1', vault)
    const stored = storedEditsForTests('u1') ?? {}
    expect(Object.values(stored).map((e) => e.blockId)).toEqual(['page-b'])
    expect(await vault.get('outbox', '1')).toEqual(ownOp)
  })
})
