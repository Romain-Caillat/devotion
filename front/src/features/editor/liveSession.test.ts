import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import * as Y from 'yjs'

const mockPush = vi.fn()
vi.mock('@/lib/api', () => ({
  pushLiveState: (...args: unknown[]) => mockPush(...args),
}))

import { LiveSession, type LiveMode, type ProviderCallbacks } from './liveSession'
import { readOfflineState, resetLiveBodyForTests, setLiveBodyUser, storeOfflineState } from '@/lib/liveBody'
import { setOfflineSession } from '@/lib/offline/readCache'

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
  isRemoteOrigin(origin: unknown) {
    return origin === this
  }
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

  it('a page opened here once opens for editing offline, from its held copy', async () => {
    const online = setup('opened yesterday')
    online.session.start()
    online.provider().sync()
    await flushPromises()
    online.session.destroy()
    // The held copy is not an unsent change, and is never pushed back.
    expect(readOfflineState('p1')).toBeNull()
    expect(readOfflineState('p1', { includeHeld: true })).not.toBeNull()

    setOfflineSession(true)
    try {
      const offline = setup('')
      offline.session.start()
      await vi.advanceTimersByTimeAsync(1_001)
      expect(offline.attachedWith).toEqual(['opened yesterday'])
      expect(offline.modes).toEqual(['live'])
      offline.doc.getText('content').insert(0, 'more ')
      // An edit made on it waits to be sent.
      expect(readOfflineState('p1')).not.toBeNull()
    } finally {
      setOfflineSession(false)
    }
  })

  it('online with a socket that never gets through, a held copy is not used (fresh body instead)', async () => {
    const online = setup('opened yesterday')
    online.session.start()
    online.provider().sync()
    await flushPromises()
    online.session.destroy()
    const s = setup('')
    s.session.start()
    await vi.advanceTimersByTimeAsync(1_001)
    expect(s.attach).not.toHaveBeenCalled()
    expect(s.modes).toEqual(['fallback'])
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

  it('keeps live edits locally until the server confirms them, even on a socket that looks connected', async () => {
    const s = setup('abc')
    s.session.start()
    s.provider().sync()
    await flushPromises()
    // The socket died without noticing: it still says connected.
    mockPush.mockRejectedValue(new TypeError('Failed to fetch'))
    s.doc.getText('content').insert(3, ' lost?')
    expect(readOfflineState('p1')).not.toBeNull()

    window.dispatchEvent(new Event('pagehide'))
    expect(mockPush).toHaveBeenCalledWith('p1', expect.any(Uint8Array), { keepalive: true })
    s.session.destroy()
    await flushPromises()
    const kept = new Y.Doc()
    Y.applyUpdate(kept, readOfflineState('p1')!)
    expect(kept.getText('content').toString()).toBe('abc lost?')
  })

  it('pushes unconfirmed edits when the editor closes, then drops the copy', async () => {
    const s = setup('abc')
    s.session.start()
    s.provider().sync()
    await flushPromises()
    s.doc.getText('content').insert(3, 'd')
    s.session.destroy()
    await vi.waitFor(() => expect(mockPush).toHaveBeenCalledTimes(1))
    await vi.waitFor(() => expect(readOfflineState('p1')).toBeNull())
  })

  it('does not count what others type as an unsaved edit', async () => {
    const s = setup('abc')
    s.session.start()
    s.provider().sync()
    await flushPromises()
    s.server.getText('content').insert(0, 'from B ')
    Y.applyUpdate(s.doc, Y.encodeStateAsUpdate(s.server), s.provider())
    expect(readOfflineState('p1')).toBeNull()
    s.session.destroy()
    await flushPromises()
    expect(mockPush).not.toHaveBeenCalled()
  })

  it('keeps the copy for edits typed while a push was in flight', async () => {
    const s = setup('abc')
    s.session.start()
    s.provider().sync()
    await flushPromises()
    let answer!: () => void
    mockPush.mockReturnValueOnce(new Promise<void>((r) => (answer = r)))
    s.doc.getText('content').insert(3, 'd')
    const flushed = s.session.flush()
    await flushPromises()
    s.doc.getText('content').insert(4, 'e')
    answer()
    expect(await flushed).toBe(true)
    const kept = new Y.Doc()
    Y.applyUpdate(kept, readOfflineState('p1')!)
    expect(kept.getText('content').toString()).toBe('abcde')
  })

  it('flush waits for the connection instead of reporting a save it did not make', async () => {
    const s = setup()
    s.session.start()
    s.doc.getText('content').insert(0, 'restored ')
    const flushed = s.session.flush()
    await vi.advanceTimersByTimeAsync(1_001)
    // Fallback: nothing was stored live; the caller saves over REST.
    expect(await flushed).toBe(false)
    expect(mockPush).not.toHaveBeenCalled()
    expect(await s.session.whenSettled()).toBe('fallback')
  })

  it('flush during connecting stores once the editor is live', async () => {
    const s = setup()
    s.session.start()
    const flushed = s.session.flush()
    s.provider().sync()
    expect(await flushed).toBe(true)
    expect(mockPush).toHaveBeenCalledTimes(1)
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
