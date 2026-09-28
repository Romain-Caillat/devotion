import { describe, it, expect, vi, beforeEach } from 'vitest'
import * as Y from 'yjs'

const mockPush = vi.fn()
vi.mock('./api', () => ({
  pushLiveState: (...args: unknown[]) => mockPush(...args),
}))

vi.mock('sonner', () => ({ toast: { warning: vi.fn(), error: vi.fn() } }))

import { listKept, resetKeptForTests, setKeptUser } from './offline/kept'
import { memoryVault } from './offline/store'
import {
  contentSaveMode,
  hasOfflineStates,
  hydrateLiveBody,
  markPageLive,
  pushState,
  readOfflineState,
  replayOfflineStates,
  resetLiveBodyForTests,
  setLiveBodyUser,
  stateToValue,
  storeOfflineState,
} from './liveBody'

function docWith(text: string): Y.Doc {
  const doc = new Y.Doc()
  doc.getText('t').insert(0, text)
  return doc
}

/** A document shaped like Plate's: `content` XmlText, one embedded
 *  XmlText per block. */
function plateDoc(text: string): Y.Doc {
  const doc = new Y.Doc()
  const p = new Y.XmlText()
  p.insert(0, text)
  p.setAttribute('type', 'p')
  doc.get('content', Y.XmlText).insertEmbed(0, p)
  return doc
}

describe('stateToValue', () => {
  it('reads blocks, text and marks back from a Yjs state', () => {
    const doc = plateDoc('hello')
    ;(doc.get('content', Y.XmlText).toDelta()[0].insert as Y.XmlText).format(0, 2, { bold: true })
    expect(stateToValue(Y.encodeStateAsUpdate(doc))).toEqual([
      { type: 'p', children: [{ text: 'he', bold: true }, { text: 'llo' }] },
    ])
  })
})

function textOf(update: Uint8Array): string {
  const doc = new Y.Doc()
  Y.applyUpdate(doc, update)
  return doc.getText('t').toString()
}

describe('contentSaveMode — where a page body is saved', () => {
  it('never sends the body through the REST autosave while live editing runs', () => {
    expect(contentSaveMode({ collab: true, readOnly: false })).toBe('live')
  })
  it('uses the REST autosave without live editing', () => {
    expect(contentSaveMode({ collab: false, readOnly: false })).toBe('queue')
  })
  it('saves nothing from a read-only page', () => {
    expect(contentSaveMode({ collab: true, readOnly: true })).toBe('none')
    expect(contentSaveMode({ collab: false, readOnly: true })).toBe('none')
  })
})

describe('offline copies of live documents', () => {
  beforeEach(() => {
    localStorage.clear()
    mockPush.mockReset()
    resetLiveBodyForTests()
    mockPush.mockResolvedValue(undefined)
    resetKeptForTests()
    setLiveBodyUser('user-1')
    setKeptUser('user-1')
  })

  it('are kept per user', () => {
    storeOfflineState('p1', docWith('mine'))
    expect(textOf(readOfflineState('p1')!)).toBe('mine')
    setLiveBodyUser('user-2')
    expect(readOfflineState('p1')).toBeNull()
  })

  it('are dropped once the server has stored the document', async () => {
    storeOfflineState('p1', docWith('old'))
    const doc = docWith('typed')
    expect(await pushState('p1', doc)).toBe(true)
    expect(mockPush).toHaveBeenCalledWith('p1', expect.any(Uint8Array), {})
    expect(textOf(mockPush.mock.calls[0][1])).toBe('typed')
    expect(readOfflineState('p1')).toBeNull()
  })

  it('are written when the server cannot be reached', async () => {
    mockPush.mockRejectedValue(new TypeError('Failed to fetch'))
    expect(await pushState('p1', docWith('offline'))).toBe(false)
    expect(textOf(readOfflineState('p1')!)).toBe('offline')
  })

  it('become a kept version, with their text, when the page is gone for good', async () => {
    storeOfflineState('p1', docWith('x'))
    mockPush.mockRejectedValue(Object.assign(new Error('gone'), { status: 404, code: 'NOT_FOUND' }))
    expect(await pushState('p1', plateDoc('lost words'))).toBe(false)
    expect(readOfflineState('p1')).toBeNull()
    expect(listKept()).toMatchObject([
      { kind: 'body', target: 'p1', code: 'NOT_FOUND', value: [{ type: 'p', children: [{ text: 'lost words' }] }] },
    ])
  })

  it('stay stored, and are not kept, when the server errors (retried later)', async () => {
    vi.useFakeTimers()
    try {
      storeOfflineState('p1', docWith('x'))
      mockPush.mockRejectedValueOnce(Object.assign(new Error('down'), { status: 503 }))
      await replayOfflineStates()
      expect(readOfflineState('p1')).not.toBeNull()
      expect(listKept()).toEqual([])
      await vi.runOnlyPendingTimersAsync()
      expect(mockPush).toHaveBeenCalledTimes(2)
      expect(readOfflineState('p1')).toBeNull()
    } finally {
      vi.useRealTimers()
    }
  })

  it('stay stored when the page cannot be kept either (no account)', async () => {
    setKeptUser(null)
    storeOfflineState('p1', docWith('x'))
    mockPush.mockRejectedValue(Object.assign(new Error('gone'), { status: 404 }))
    await replayOfflineStates()
    expect(readOfflineState('p1')).not.toBeNull()
  })

  it('are kept, not sent, when too big for a closing tab', async () => {
    const big = docWith('x'.repeat(70_000))
    expect(await pushState('p1', big, { keepalive: true })).toBe(false)
    expect(mockPush).not.toHaveBeenCalled()
    expect(readOfflineState('p1')).not.toBeNull()
  })

  it('left by a previous session are sent at sign-in', async () => {
    const vault = memoryVault()
    resetLiveBodyForTests()
    await hydrateLiveBody('user-1', vault)
    setLiveBodyUser('user-1')
    storeOfflineState('p1', docWith('from yesterday'))
    await vi.waitFor(async () => expect(await vault.list('live_docs')).toHaveLength(1))
    mockPush.mockClear()
    // The next session reads it back from the vault.
    resetLiveBodyForTests()
    await hydrateLiveBody('user-1', vault)
    setLiveBodyUser('user-1')
    await vi.waitFor(() => expect(mockPush).toHaveBeenCalled())
    expect(mockPush.mock.calls[0][0]).toBe('p1')
    expect(textOf(mockPush.mock.calls[0][1])).toBe('from yesterday')
    await vi.waitFor(() => expect(readOfflineState('p1')).toBeNull())
  })

  it('stay stored while the network is still down', async () => {
    storeOfflineState('p1', docWith('later'))
    mockPush.mockRejectedValue(new TypeError('Failed to fetch'))
    await replayOfflineStates()
    expect(readOfflineState('p1')).not.toBeNull()
  })

  it('count as unsent at sign-out, except the page open in an editor', () => {
    expect(hasOfflineStates()).toBe(false)
    storeOfflineState('p1', docWith('open'))
    const close = markPageLive('p1')
    // The open editor's socket carries its edits; no warning for it.
    expect(hasOfflineStates()).toBe(false)
    close()
    expect(hasOfflineStates()).toBe(true)
    setLiveBodyUser('user-2')
    expect(hasOfflineStates()).toBe(false)
  })
})
