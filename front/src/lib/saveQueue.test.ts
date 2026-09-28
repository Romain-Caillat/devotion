import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

const mockUpdateBlock = vi.fn()
const mockGetPage = vi.fn()
const mockReplayTitle = vi.fn()
vi.mock('./api', () => ({
  updateBlock: (...args: unknown[]) => mockUpdateBlock(...args),
  fetchPage: (...args: unknown[]) => mockGetPage(...args),
  replayTitle: (...args: unknown[]) => mockReplayTitle(...args),
}))
const mockToastWarning = vi.fn()
vi.mock('sonner', () => ({
  toast: { error: vi.fn(), warning: (...a: unknown[]) => mockToastWarning(...a) },
}))

import { listKept, resetKeptForTests, setKeptUser } from './offline/kept'

import {
  flush,
  getSaveSnapshot,
  queueSave,
  listUnsentEdits,
  replayStored,
  serializeField,
  setSaveQueueUser,
  seedStoredEditsForTests,
  storedEditsForTests,
} from './saveQueue'

const stored = () => storedEditsForTests('user-1') ?? {}
const block = (properties: Record<string, unknown>) => ({ id: 'p1', properties })

describe('serializeField', () => {
  it('ignores key order, which the database does not keep', () => {
    expect(serializeField('content', [{ type: 'p', id: 'x' }])).toBe(
      serializeField('content', [{ id: 'x', type: 'p' }]),
    )
  })
})

describe('saveQueue', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    mockUpdateBlock.mockReset()
    mockGetPage.mockReset()
    mockToastWarning.mockReset()
    mockGetPage.mockResolvedValue(block({ title: 'Old' }))
    // A title goes out with its base; by default the server holds it.
    mockReplayTitle.mockReset()
    mockReplayTitle.mockImplementation(async (id: string, title: string) => ({
      data: await mockUpdateBlock(id, { title }),
      superseded: [],
    }))
    resetKeptForTests()
    setSaveQueueUser('user-1')
    setKeptUser('user-1')
  })
  afterEach(() => vi.useRealTimers())

  it('keeps an edit on this device until the server confirms it', async () => {
    let resolve!: (b: unknown) => void
    mockUpdateBlock.mockReturnValue(new Promise((r) => (resolve = r)))
    queueSave({ blockId: 'p1', field: 'title', value: 'New', base: serializeField('title', 'Old') })
    expect(stored()['p1:title'].value).toBe('New')

    const done = flush('p1', 'title')
    expect(stored()['p1:title'].value).toBe('New')
    resolve(block({ title: 'New' }))
    await done
    expect(storedEditsForTests('user-1')).toBeNull()
    expect(getSaveSnapshot().state).toBe('saved')
  })

  it('flush sends at once instead of waiting for the debounce', async () => {
    mockUpdateBlock.mockResolvedValue(block({ title: 'New' }))
    queueSave({ blockId: 'p1', field: 'title', value: 'New', base: '"Old"' }, { delay: 10_000 })
    await flush('p1', 'title')
    expect(mockUpdateBlock).toHaveBeenCalledWith('p1', { title: 'New' })
  })

  it('a body is sent with the body it was edited from, so others\' edits are kept', async () => {
    mockUpdateBlock.mockResolvedValue(block({ content: [] }))
    const base = [{ type: 'p', children: [{ text: 'old' }] }]
    const value = [{ type: 'p', children: [{ text: 'new' }] }]
    queueSave({ blockId: 'p1', field: 'content', value, base: serializeField('content', base) })
    await flush('p1', 'content')
    expect(mockUpdateBlock).toHaveBeenCalledWith('p1', { content: value }, { base: { content: base } })
  })

  it('a network failure keeps the edit and the online event resends it', async () => {
    mockUpdateBlock.mockRejectedValueOnce(new TypeError('Failed to fetch'))
    queueSave({ blockId: 'p1', field: 'content', value: [{ text: 'hi' }], base: '[]' })
    await flush('p1', 'content')
    expect(getSaveSnapshot().state).toBe('retrying')
    expect(stored()['p1:content'].value).toEqual([{ text: 'hi' }])

    mockUpdateBlock.mockResolvedValue(block({ content: [{ text: 'hi' }] }))
    mockGetPage.mockResolvedValue(block({ content: [] }))
    window.dispatchEvent(new Event('online'))
    await vi.waitFor(() => expect(mockUpdateBlock).toHaveBeenCalledTimes(2))
    await vi.waitFor(() => expect(storedEditsForTests('user-1')).toBeNull())
  })

  it('a refusal for good becomes a kept version, not retried forever', async () => {
    const onRejected = vi.fn()
    mockUpdateBlock.mockRejectedValue(
      Object.assign(new Error('gone'), { status: 404, code: 'NOT_FOUND' }),
    )
    queueSave({ blockId: 'p1', field: 'content', value: [{ text: 'mine' }], base: '[]' }, { onRejected })
    await flush('p1', 'content')
    expect(onRejected).toHaveBeenCalled()
    expect(getSaveSnapshot().state).toBe('error')
    expect(storedEditsForTests('user-1')).toBeNull()
    expect(listKept()).toMatchObject([
      { kind: 'body', target: 'p1', value: [{ text: 'mine' }], code: 'NOT_FOUND' },
    ])
    await vi.runAllTimersAsync()
    expect(mockUpdateBlock).toHaveBeenCalledTimes(1)
  })

  it('a refusal that cannot be kept (no room) stays in the queue instead', async () => {
    setKeptUser(null)
    mockUpdateBlock.mockRejectedValueOnce(Object.assign(new Error('bad'), { status: 400 }))
    queueSave({ blockId: 'p1', field: 'title', value: 'x', base: '"Old"' })
    await flush('p1', 'title')
    expect(stored()['p1:title'].value).toBe('x')
  })

  it('a server error is retried with backoff, then saved', async () => {
    mockUpdateBlock
      .mockRejectedValueOnce(Object.assign(new Error('down'), { status: 503 }))
      .mockResolvedValue(block({ title: 'x' }))
    queueSave({ blockId: 'p1', field: 'title', value: 'x', base: '"Old"' })
    await flush('p1', 'title')
    expect(getSaveSnapshot().state).toBe('retrying')
    await vi.runAllTimersAsync()
    expect(mockUpdateBlock).toHaveBeenCalledTimes(2)
    expect(storedEditsForTests('user-1')).toBeNull()
    expect(listKept()).toEqual([])
  })

  it('lists what waits, including edits left by an earlier session', () => {
    setSaveQueueUser(null)
    mockGetPage.mockReturnValue(new Promise(() => {}))
    seedStoredEditsForTests('user-1', { 'p2:title': { blockId: 'p2', field: 'title', value: 'B', base: '""', at: 5 } })
    setSaveQueueUser('user-1')
    queueSave({ blockId: 'p1', field: 'content', value: [], base: '[]' })
    expect(listUnsentEdits().map((e) => `${e.blockId}:${e.field}`).sort()).toEqual([
      'p1:content',
      'p2:title',
    ])
  })

  it('a stored edit whose page is gone is kept at replay', async () => {
    seedStoredEditsForTests('user-1', { 'p1:title': { blockId: 'p1', field: 'title', value: 'Mine', base: '"Old"', at: 1 } })
    mockGetPage.mockRejectedValue(Object.assign(new Error('gone'), { status: 404, code: 'NOT_FOUND' }))
    await replayStored()
    expect(storedEditsForTests('user-1')).toBeNull()
    expect(listKept()).toMatchObject([{ kind: 'title', value: 'Mine', code: 'NOT_FOUND' }])
  })

  it('a stored edit whose replay fails for now survives other saves', async () => {
    seedStoredEditsForTests('user-1', { 'p2:title': { blockId: 'p2', field: 'title', value: 'B', base: '""', at: 5 } })
    mockGetPage.mockRejectedValueOnce(new TypeError('Failed to fetch'))
    await replayStored()
    mockUpdateBlock.mockResolvedValue(block({ title: 'A' }))
    queueSave({ blockId: 'p1', field: 'title', value: 'A', base: '"Old"' })
    await flush('p1', 'title')
    expect(stored()['p2:title'].value).toBe('B')
  })

  it('replays a stored edit when the server still holds its base', async () => {
    seedStoredEditsForTests('user-1', { 'p1:title': { blockId: 'p1', field: 'title', value: 'New', base: '"Old"', at: 1 } })
    mockUpdateBlock.mockResolvedValue(block({ title: 'New' }))
    await replayStored()
    await vi.runAllTimersAsync()
    expect(mockUpdateBlock).toHaveBeenCalledWith('p1', { title: 'New' })
  })

  it('a replayed title wins over one changed elsewhere, which is kept (last writer wins)', async () => {
    seedStoredEditsForTests('user-1', { 'p1:title': { blockId: 'p1', field: 'title', value: 'Mine', base: '"Old"', at: 1 } })
    mockGetPage.mockResolvedValue(block({ title: 'Changed elsewhere' }))
    mockReplayTitle.mockResolvedValue({
      data: block({ title: 'Mine' }),
      superseded: [{ cell: 'title', serverValue: 'Changed elsewhere' }],
    })
    await replayStored()
    await vi.runAllTimersAsync()
    // Sent on the title it was made on, not the serialized form.
    expect(mockReplayTitle).toHaveBeenCalledWith('p1', 'Mine', 'Old', {})
    expect(storedEditsForTests('user-1')).toBeNull()
    expect(listKept()).toMatchObject([{ kind: 'title', value: 'Changed elsewhere', code: 'SUPERSEDED' }])
  })

  it('never overwrites newer server body on replay; offers to restore instead', async () => {
    seedStoredEditsForTests('user-1', {
      'p1:content': { blockId: 'p1', field: 'content', value: [{ text: 'mine' }], base: '[]', at: 1 },
    })
    mockGetPage.mockResolvedValue(block({ content: [{ text: 'elsewhere' }] }))
    await replayStored()
    await vi.runAllTimersAsync()
    expect(mockUpdateBlock).not.toHaveBeenCalled()
    expect(mockToastWarning).toHaveBeenCalled()
    expect(storedEditsForTests('user-1')).toBeNull()
    expect(listKept()).toMatchObject([{ kind: 'body', code: 'CONFLICT' }])
  })

  it('keeps one user’s unsaved edits away from another user', () => {
    queueSave({ blockId: 'p1', field: 'title', value: 'A', base: '"Old"' })
    expect(storedEditsForTests('user-1')).not.toBeNull()
    expect(storedEditsForTests('user-2')).toBeNull()
  })

  it('never sends a signed-out account’s edit once another account signs in', async () => {
    mockUpdateBlock.mockResolvedValue(block({ title: 'A' }))
    queueSave({ blockId: 'p1', field: 'title', value: 'A', base: '"Old"' }, { delay: 1_000 })
    setSaveQueueUser(null)
    setSaveQueueUser('user-2')
    await vi.runAllTimersAsync()
    expect(mockUpdateBlock).not.toHaveBeenCalled()
    // Still on this device, for user-1's next sign-in.
    expect(stored()['p1:title'].value).toBe('A')
  })

  it('a retry started for the previous account does not come back in the next one’s queue', async () => {
    let reject!: (e: unknown) => void
    mockUpdateBlock.mockReturnValueOnce(new Promise((_, r) => (reject = r)))
    queueSave({ blockId: 'p1', field: 'title', value: 'A', base: '"Old"' })
    const sending = flush('p1', 'title')
    setSaveQueueUser('user-2')
    reject(Object.assign(new Error('offline'), { status: 503 }))
    await sending
    await vi.runAllTimersAsync()
    expect(mockUpdateBlock).toHaveBeenCalledTimes(1)
    expect(storedEditsForTests('user-2')).toBeNull()
  })
})
