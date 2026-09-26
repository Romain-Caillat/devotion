import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import * as Y from 'yjs'

const mockPush = vi.fn()
vi.mock('@/lib/api', () => ({
  pushLiveState: (...args: unknown[]) => mockPush(...args),
}))

import { LiveSession, type LiveMode, type ProviderCallbacks } from './liveSession'
import { readOfflineState, resetLiveBodyForTests, setLiveBodyUser, storeOfflineState } from '@/lib/liveBody'

/** A socket we drive by hand; `server` plays the reference copy. */
class FakeProvider {
  isConnected = false
  isSynced = false
  destroyed = false
  private readonly doc: Y.Doc
  private readonly server: Y.Doc
  private readonly callbacks: ProviderCallbacks
  constructor(doc: Y.Doc, server: Y.Doc, callbacks: ProviderCallbacks) {
    this.doc = doc
    this.server = server
    this.callbacks = callbacks
  }
  connect() {}
  destroy() {
    this.destroyed = true
    this.isConnected = false
  }
  /** The server answers: its state goes in, then `synced`. */
  sync() {
    Y.applyUpdate(this.doc, Y.encodeStateAsUpdate(this.server), this)
    this.isConnected = true
    this.isSynced = true
    this.callbacks.onSyncChange(true)
  }
  drop() {
    this.isConnected = false
    this.isSynced = false
    this.callbacks.onSyncChange(false)
  }
}

function setup(serverText = 'from the server') {
  const server = new Y.Doc()
  server.getText('content').insert(0, serverText)
  const doc = new Y.Doc()
  const modes: LiveMode[] = []
  let provider!: FakeProvider
  const attach = vi.fn(() => {
    attachedWith.push(doc.getText('content').toString())
  })
  const attachedWith: string[] = []
  const detach = vi.fn()
  const session = new LiveSession({
    pageId: 'p1',
    doc,
    createProvider: (callbacks) => (provider = new FakeProvider(doc, server, callbacks)),
    attach,
    detach,
    onModeChange: (m) => modes.push(m),
    connectTimeoutMs: 1_000,
  })
  return { session, doc, server, modes, attach, attachedWith, detach, provider: () => provider }
}

const flushPromises = () => new Promise<void>((r) => setTimeout(r, 0))

describe('LiveSession — the editor and the server-held document', () => {
  beforeEach(() => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    localStorage.clear()
    mockPush.mockReset()
    mockPush.mockResolvedValue(undefined)
    resetLiveBodyForTests()
    setLiveBodyUser('user-1')
  })
  afterEach(() => vi.useRealTimers())

  it('attaches the editor only once it holds the server state, never an empty document', async () => {
    const s = setup()
    s.session.start()
    expect(s.attach).not.toHaveBeenCalled()
    expect(s.session.getMode()).toBe('connecting')
    s.provider().sync()
    await flushPromises()
    expect(s.attachedWith).toEqual(['from the server'])
    expect(s.modes).toEqual(['live'])
  })

  it('falls back to the REST autosave when the socket never gets through', async () => {
    const s = setup()
    s.session.start()
    await vi.advanceTimersByTimeAsync(1_001)
    expect(s.attach).not.toHaveBeenCalled()
    expect(s.provider().destroyed).toBe(true)
    expect(s.modes).toEqual(['fallback'])
    // A late answer does not switch this visit to live editing.
    s.provider().sync()
    await flushPromises()
    expect(s.attach).not.toHaveBeenCalled()
  })

  it('works offline from a copy kept by an earlier offline visit', async () => {
    const earlier = new Y.Doc()
    earlier.getText('content').insert(0, 'typed offline yesterday')
    storeOfflineState('p1', earlier)
    const s = setup()
    s.session.start()
    await vi.advanceTimersByTimeAsync(1_001)
    expect(s.attachedWith).toEqual(['typed offline yesterday'])
    expect(s.modes).toEqual(['live'])
  })

  it('keeps offline edits locally, then stores them once reconnected', async () => {
    const s = setup('abc')
    s.session.start()
    s.provider().sync()
    await flushPromises()

    s.provider().drop()
    s.doc.getText('content').insert(3, ' offline')
    expect(readOfflineState('p1')).not.toBeNull()

    s.provider().sync()
    await vi.waitFor(() => expect(mockPush).toHaveBeenCalledTimes(1))
    const sent = new Y.Doc()
    Y.applyUpdate(sent, mockPush.mock.calls[0][1])
    expect(sent.getText('content').toString()).toBe('abc offline')
    await vi.waitFor(() => expect(readOfflineState('p1')).toBeNull())
  })

  it('does not keep a local copy of edits the server hears live', async () => {
    const s = setup()
    s.session.start()
    s.provider().sync()
    await flushPromises()
    s.doc.getText('content').insert(0, 'online ')
    expect(readOfflineState('p1')).toBeNull()
    expect(mockPush).not.toHaveBeenCalled()
  })

  it('flush stores everything the editor holds, and keeps it locally when offline', async () => {
    const s = setup()
    s.session.start()
    s.provider().sync()
    await flushPromises()
    expect(await s.session.flush()).toBe(true)
    expect(mockPush).toHaveBeenCalledWith('p1', expect.any(Uint8Array), {})

    mockPush.mockRejectedValue(new TypeError('Failed to fetch'))
    expect(await s.session.flush()).toBe(false)
    expect(readOfflineState('p1')).not.toBeNull()
  })

  it('never attaches after being torn down', async () => {
    const s = setup()
    s.session.start()
    s.session.destroy()
    s.provider().sync()
    await flushPromises()
    expect(s.attach).not.toHaveBeenCalled()
    expect(s.detach).not.toHaveBeenCalled()
    expect(s.provider().destroyed).toBe(true)
  })

  it('detaches the editor it attached', async () => {
    const s = setup()
    s.session.start()
    s.provider().sync()
    await flushPromises()
    s.session.destroy()
    expect(s.detach).toHaveBeenCalledTimes(1)
  })
})
