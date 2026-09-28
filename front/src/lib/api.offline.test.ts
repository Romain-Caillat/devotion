import { describe, it, expect, vi, afterEach } from 'vitest'
import { refreshRequest } from './api'

// platform/work-offline — the session restore tells "no network" from
// "server restarting" by the refresh error: no HTTP status means the
// request never got an answer. Pin that on the real request path.
describe('refresh errors seen by the offline start', () => {
  afterEach(() => vi.unstubAllGlobals())

  it('a request that never got an answer carries no status', async () => {
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('Failed to fetch')))
    const err = await refreshRequest().catch((e: unknown) => e)
    expect((err as { status?: number }).status).toBeUndefined()
  })

  it('a server that answers 502 carries its status', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue(new Response('Bad Gateway', { status: 502 })),
    )
    const err = await refreshRequest().catch((e: unknown) => e)
    expect((err as { status?: number }).status).toBe(502)
  })
})

describe('pages read without the server (platform/work-offline)', () => {
  afterEach(async () => {
    vi.unstubAllGlobals()
    const { resetStoreForTests } = await import('./offline/store')
    const { resetReadCacheForTests, setOfflineSession } = await import('./offline/readCache')
    setOfflineSession(false)
    resetReadCacheForTests()
    resetStoreForTests()
  })

  it('a page read online opens offline from the vault; one never read says so', async () => {
    const { getPage } = await import('./api')
    const store = await import('./offline/store')
    const { setOfflineSession, servedFromVaultAt } = await import('./offline/readCache')
    const vault = store.memoryVault()
    store.setCurrentVault(vault)
    store.setVaultReady(Promise.resolve(vault))
    const page = { id: 'p1', type: 'page', parentId: null, properties: { title: 'Courses' } }
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify({ data: page }), { status: 200, headers: { 'Content-Type': 'application/json' } })))
    expect((await getPage('p1')).properties.title).toBe('Courses')
    await vi.waitFor(async () => expect(await vault.get('blocks', 'p1')).toBeDefined())

    setOfflineSession(true)
    const fetchSpy = vi.fn()
    vi.stubGlobal('fetch', fetchSpy)
    expect((await getPage('p1')).properties.title).toBe('Courses')
    expect(servedFromVaultAt('p1')).toEqual(expect.any(Number))
    const err = await getPage('p2').catch((e: unknown) => e)
    expect((err as { code?: string }).code).toBe('OFFLINE_UNAVAILABLE')
    expect(fetchSpy).not.toHaveBeenCalled()
  })

  it('a read left waiting while the start restores answers from the vault once offline', async () => {
    const { getPage } = await import('./api')
    const store = await import('./offline/store')
    const { setOfflineSession } = await import('./offline/readCache')
    const vault = store.memoryVault()
    store.setCurrentVault(vault)
    store.setVaultReady(Promise.resolve(vault))
    const page = { id: 'p1', type: 'page', parentId: null, properties: { title: 'Courses' } }
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify({ data: page }), { status: 200, headers: { 'Content-Type': 'application/json' } })))
    await getPage('p1')
    await vi.waitFor(async () => expect(await vault.get('blocks', 'p1')).toBeDefined())

    // The next request never answers (it waits behind the session gate).
    vi.stubGlobal('fetch', vi.fn().mockReturnValue(new Promise(() => undefined)))
    const pending = getPage('p1')
    setOfflineSession(true)
    expect((await pending).properties.title).toBe('Courses')
  })

  it('a read issued at start, before the last account vault opens, answers from it once open', async () => {
    const { getPage } = await import('./api')
    const store = await import('./offline/store')
    const { setOfflineSession } = await import('./offline/readCache')
    const vault = store.memoryVault()
    await vault.put('blocks', 'p1', { block: { id: 'p1', type: 'page', parentId: null, properties: { title: 'Courses' } }, cachedAt: 1 })
    store.setCurrentVault(null)
    store.setVaultReady(Promise.resolve(null))
    vi.stubGlobal('fetch', vi.fn().mockReturnValue(new Promise(() => undefined)))
    const pending = getPage('p1')
    setOfflineSession(true)
    // The offline session then opens the account's vault.
    store.setCurrentVault(vault)
    store.setVaultReady(Promise.resolve(vault))
    expect((await pending).properties.title).toBe('Courses')
  })
})
