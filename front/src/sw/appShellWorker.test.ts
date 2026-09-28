import { describe, it, expect, vi } from 'vitest'
import { serviceWorkerSource } from './appShellWorker'

const ORIGIN = 'https://devotion.test'

/** A fake worker global running the real generated worker file. */
function bootWorker(precache = ['/', '/index.html', '/assets/index-abc123.js']) {
  const listeners = new Map<string, (event: unknown) => void>()
  const stores = new Map<string, Map<string, Response>>()
  const put = vi.fn()
  const keyOf = (r: Request | string) => new URL(typeof r === 'string' ? r : r.url, ORIGIN).pathname
  const openCache = (name: string) => {
    if (!stores.has(name)) stores.set(name, new Map())
    const store = stores.get(name)!
    return {
      addAll: async (reqs: Request[]) => {
        for (const r of reqs) store.set(keyOf(r), new Response(`cached ${keyOf(r)}`))
      },
      // Like a real cache behind `Vary: Origin`: a request carrying an
      // Origin header only matches with `ignoreVary`.
      match: async (r: Request | string, opts?: { ignoreVary?: boolean }) =>
        typeof r !== 'string' && r.headers.has('origin') && !opts?.ignoreVary
          ? undefined
          : store.get(keyOf(r))?.clone(),
      put,
    }
  }
  const network = vi.fn(async (r: Request) => new Response(`network ${keyOf(r)}`))
  const skipWaiting = vi.fn(async () => {})
  const scope = {
    location: { origin: ORIGIN },
    caches: {
      open: async (name: string) => openCache(name),
      keys: async () => [...stores.keys()],
      delete: async (name: string) => stores.delete(name),
    },
    clients: { claim: async () => {} },
    skipWaiting,
    fetch: network,
    addEventListener: (type: string, fn: (event: unknown) => void) => listeners.set(type, fn),
  }
  new Function('self', serviceWorkerSource('abc1234', precache))(scope)

  async function lifecycle(type: 'install' | 'activate') {
    let done: Promise<unknown> = Promise.resolve()
    listeners.get(type)!({ waitUntil: (p: Promise<unknown>) => (done = p) })
    await done
  }
  /** Dispatches a fetch; `null` when the worker let it go to the network untouched. */
  async function request(path: string, init: RequestInit = {}, mode?: RequestMode) {
    const req = new Request(new URL(path, ORIGIN), init)
    if (mode) Object.defineProperty(req, 'mode', { value: mode })
    let answer: Promise<Response> | null = null
    listeners.get('fetch')!({
      request: req,
      respondWith: (r: Promise<Response>) => {
        answer = r
      },
    })
    if (!answer) return null
    return (await (answer as Promise<Response>)).text()
  }
  return { lifecycle, request, stores, put, network, skipWaiting, listeners }
}

describe('app shell service worker (platform/work-offline)', () => {
  it('serves a module script sent with an Origin header from the precache', async () => {
    const w = bootWorker()
    await w.lifecycle('install')
    expect(await w.request('/assets/index-abc123.js', { headers: { origin: ORIGIN } })).toBe(
      'cached /assets/index-abc123.js',
    )
    expect(w.network).not.toHaveBeenCalled()
  })

  it('precaches the build under a cache named after its version', async () => {
    const w = bootWorker()
    await w.lifecycle('install')
    expect([...w.stores.keys()]).toEqual(['devotion-shell-abc1234'])
    expect([...w.stores.get('devotion-shell-abc1234')!.keys()]).toContain('/assets/index-abc123.js')
  })

  it('never answers nor stores API, GraphQL, WebSocket or CalDAV requests', async () => {
    const w = bootWorker(['/', '/index.html', '/api/me'])
    await w.lifecycle('install')
    expect(await w.request('/api/me')).toBeNull()
    expect(await w.request('/api/graphql', { method: 'POST', body: '{}' })).toBeNull()
    expect(await w.request('/api/graphql?query=x')).toBeNull()
    expect(await w.request('/api/collab/1', { headers: { upgrade: 'websocket' } })).toBeNull()
    expect(await w.request('/api/blocks/1', {}, 'navigate')).toBeNull()
    expect(await w.request('/dav/calendars/')).toBeNull()
    expect(await w.request('/.well-known/caldav')).toBeNull()
    expect(await w.request('https://elsewhere.test/x.js')).toBeNull()
    expect(w.put).not.toHaveBeenCalled()
    expect(w.network).not.toHaveBeenCalled()
  })

  it('serves app routes and assets from the kept copy, without the network', async () => {
    const w = bootWorker()
    await w.lifecycle('install')
    expect(await w.request('/page/42', {}, 'navigate')).toBe('cached /index.html')
    expect(await w.request('/assets/index-abc123.js')).toBe('cached /assets/index-abc123.js')
    expect(w.network).not.toHaveBeenCalled()
    // Not in this build: the network, and nothing is added to the cache.
    expect(await w.request('/assets/other.js')).toBe('network /assets/other.js')
    expect(w.put).not.toHaveBeenCalled()
  })

  it('takes over only when the page asks, and drops older versions then', async () => {
    const w = bootWorker()
    w.stores.set('devotion-shell-old', new Map())
    w.stores.set('someone-else', new Map())
    await w.lifecycle('install')
    expect(w.skipWaiting).not.toHaveBeenCalled()
    w.listeners.get('message')!({ data: { type: 'SKIP_WAITING' } })
    expect(w.skipWaiting).toHaveBeenCalledTimes(1)
    await w.lifecycle('activate')
    expect([...w.stores.keys()].sort()).toEqual(['devotion-shell-abc1234', 'someone-else'])
  })
})
