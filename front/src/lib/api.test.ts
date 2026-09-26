import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { emptyViewConfig } from './types'

/**
 * Regression test — pin every read-side GraphQL query to
 * `requestPolicy: 'network-only'`.
 *
 * urql's default `cacheExchange` is `cache-first`, so two successive
 * `.query(...).toPromise()` calls for the same operation + variables
 * resolve from the in-memory document cache without hitting the
 * network on the second call. That is exactly the wrong behaviour for
 * Devotion's data-fetching layer, because:
 *
 * 1. Mutations that modify the same blocks (createEntry,
 *    updateEntryValues, updateViewConfig, updatePropertyOptions, ...)
 *    are sent over REST, not GraphQL, so they NEVER invalidate the
 *    urql document cache.
 * 2. DatabaseView and its sub-views (Table / Kanban / Calendar /
 *    Gallery / Timeline) are sibling routes to PageView; navigating
 *    from `/database/{id}` to `/page/{id}` unmounts DatabaseView, and
 *    the back navigation remounts it. The remount fires the initial
 *    `useEffect` fetches again — but with `cache-first` they read the
 *    pre-mutation cache and the user sees stale data until a hard
 *    reload.
 *
 * The fix is to pin all four read-side GraphQL helpers to
 * `requestPolicy: 'network-only'` so every initial mount fetch hits
 * the server. Realtime subscriptions handle in-session updates;
 * the cache buys nothing here.
 *
 * If a future change drops `requestPolicy: 'network-only'` from any
 * of the four helpers, the matching test below will fail because the
 * second `.toPromise()` call will resolve from cache without a fetch.
 */
describe('api — read-side queries are pinned to network-only', () => {
  // graphql.ts opens a WebSocket on import; stub it out so jsdom does
  // not throw on construction.
  const originalWebSocket = globalThis.WebSocket
  beforeEach(() => {
    // @ts-expect-error — minimal stub, enough to satisfy graphql-ws
    globalThis.WebSocket = class {
      constructor() {
        /* no-op */
      }
      close() {
        /* no-op */
      }
      addEventListener() {
        /* no-op */
      }
      removeEventListener() {
        /* no-op */
      }
    }
    // Reset the urql document cache between tests by re-importing the
    // module graph. Vitest does this via `vi.resetModules()`.
    vi.resetModules()
  })
  afterEach(() => {
    globalThis.WebSocket = originalWebSocket
    vi.restoreAllMocks()
  })

  function stubFetch(payload: unknown) {
    return vi.spyOn(globalThis, 'fetch').mockImplementation(() =>
      Promise.resolve(
        new Response(JSON.stringify(payload), {
          status: 200,
          headers: { 'Content-Type': 'application/graphql-response+json' },
        }),
      ),
    )
  }

  it('getBlockGql hits the network on every call, even with identical id', async () => {
    const fetchSpy = stubFetch({
      data: { block: { id: 'x', type: 'collection', properties: {} } },
    })

    const { getBlockGql } = await import('./api')
    await getBlockGql('x')
    await getBlockGql('x')

    expect(fetchSpy).toHaveBeenCalledTimes(2)
  })

  it('getCollectionViews hits the network on every call', async () => {
    const fetchSpy = stubFetch({
      data: {
        collectionViews: [
          {
            id: 'view-1',
            type: 'collection-view',
            parentId: 'col-1',
            properties: { viewType: 'table', name: 'Table' },
          },
        ],
      },
    })

    const { getCollectionViews } = await import('./api')
    await getCollectionViews('col-1')
    await getCollectionViews('col-1')

    expect(fetchSpy).toHaveBeenCalledTimes(2)
  })

  it('listCollectionEntries hits the network on every call', async () => {
    const fetchSpy = stubFetch({ data: { collectionEntries: [] } })

    const { listCollectionEntries } = await import('./api')
    await listCollectionEntries('col-1')
    await listCollectionEntries('col-1')

    expect(fetchSpy).toHaveBeenCalledTimes(2)
  })

  it('listFilteredCollectionEntries hits the network on every call', async () => {
    const fetchSpy = stubFetch({ data: { collectionEntries: [] } })

    const { listFilteredCollectionEntries } = await import('./api')
    const config = emptyViewConfig()
    await listFilteredCollectionEntries('col-1', config)
    await listFilteredCollectionEntries('col-1', config)

    expect(fetchSpy).toHaveBeenCalledTimes(2)
  })

  it('a stale cache entry from a previous call does NOT shadow a fresh fetch', async () => {
    // Simulate the back-navigation regression: first fetch returns a
    // collection schema with a single Title property; a "mutation"
    // happens server-side (we bypass urql here, just like the real
    // REST createPropertyOptions / updateValues paths do), then the
    // second fetch should pick up the new schema with the added Date
    // property. With `cache-first`, the second call would resolve
    // from the cache and never see the Date column. With
    // `network-only`, it hits the server and gets the fresh schema.
    let callCount = 0
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockImplementation(() => {
      callCount += 1
      const schema =
        callCount === 1
          ? [{ name: 'Title', type: 'text' }]
          : [
              { name: 'Title', type: 'text' },
              { name: 'Due', type: 'date' },
            ]
      return Promise.resolve(
        new Response(
          JSON.stringify({
            data: {
              block: {
                id: 'col-1',
                type: 'collection',
                properties: { schema },
              },
            },
          }),
          {
            status: 200,
            headers: { 'Content-Type': 'application/graphql-response+json' },
          },
        ),
      )
    })

    const { getBlockGql } = await import('./api')
    const first = await getBlockGql('col-1')
    const second = await getBlockGql('col-1')

    expect(fetchSpy).toHaveBeenCalledTimes(2)
    expect(
      (first.properties as { schema: Array<{ name: string }> }).schema,
    ).toHaveLength(1)
    expect(
      (second.properties as { schema: Array<{ name: string }> }).schema,
    ).toHaveLength(2)
  })
})

// ============================================================
// Story 4.1 — auth bridge + transparent refresh
// ============================================================

describe('api device mode (access/register-devices)', () => {
  beforeEach(() => {
    vi.resetModules()
  })
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it("speaks for the device and never sends the signed-in user's token", async () => {
    const { registerAuthBridge, setDeviceMode, listPageTree } = await import('./api')
    registerAuthBridge({
      getAccessToken: () => 'owner-access-token',
      refresh: vi.fn(),
      onUnauthenticated: vi.fn(),
    })
    setDeviceMode(true)
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(JSON.stringify([]), {
        status: 200,
        headers: { 'Content-Type': 'application/json' },
      }),
    )
    await listPageTree()
    const headers = new Headers((fetchSpy.mock.calls[0][1] as RequestInit).headers)
    expect(headers.get('X-Device')).toBe('1')
    expect(headers.get('Authorization')).toBeNull()
    setDeviceMode(false)
    registerAuthBridge(null)
  })

  it('a revoked device is told so, and never falls back to a user refresh', async () => {
    const refresh = vi.fn().mockResolvedValue('owner-token')
    const onRevoked = vi.fn()
    const { registerAuthBridge, setDeviceMode, listPageTree } = await import('./api')
    registerAuthBridge({ getAccessToken: () => null, refresh, onUnauthenticated: vi.fn() })
    setDeviceMode(true, onRevoked)
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(JSON.stringify({ error: { code: 'INVALID_DEVICE_TOKEN' } }), {
        status: 401,
        headers: { 'Content-Type': 'application/json' },
      }),
    )
    await expect(listPageTree()).rejects.toThrow()
    expect(onRevoked).toHaveBeenCalledTimes(1)
    expect(refresh).not.toHaveBeenCalled()
    setDeviceMode(false)
    registerAuthBridge(null)
  })
})

describe('api auth bridge (Story 4.1)', () => {
  beforeEach(() => {
    vi.resetModules()
  })
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('attaches Authorization: Bearer when accessToken is present', async () => {
    const { registerAuthBridge, listPageTree } = await import('./api')
    registerAuthBridge({
      getAccessToken: () => 'test-access-token',
      refresh: vi.fn(),
      onUnauthenticated: vi.fn(),
    })
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(JSON.stringify([]), {
        status: 200,
        headers: { 'Content-Type': 'application/json' },
      }),
    )
    await listPageTree()
    const init = fetchSpy.mock.calls[0][1] as RequestInit
    const headers = new Headers(init.headers)
    expect(headers.get('Authorization')).toBe('Bearer test-access-token')
    registerAuthBridge(null)
  })

  it('on 401 calls refresh and retries once with the new token', async () => {
    const refresh = vi.fn().mockResolvedValue('new-access-token')
    const onUnauthenticated = vi.fn()
    const { registerAuthBridge, listPageTree } = await import('./api')
    registerAuthBridge({
      getAccessToken: () => 'stale-access-token',
      refresh,
      onUnauthenticated,
    })
    let call = 0
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockImplementation(() => {
      call += 1
      if (call === 1) {
        return Promise.resolve(
          new Response(JSON.stringify({ error: { code: 'INVALID_ACCESS_TOKEN' } }), {
            status: 401,
            headers: { 'Content-Type': 'application/json' },
          }),
        )
      }
      return Promise.resolve(
        new Response(JSON.stringify([]), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        }),
      )
    })
    await listPageTree()
    expect(refresh).toHaveBeenCalledTimes(1)
    expect(fetchSpy).toHaveBeenCalledTimes(2)
    // Second call should use the new token.
    const secondInit = fetchSpy.mock.calls[1][1] as RequestInit
    const headers = new Headers(secondInit.headers)
    expect(headers.get('Authorization')).toBe('Bearer new-access-token')
    expect(onUnauthenticated).not.toHaveBeenCalled()
    registerAuthBridge(null)
  })

  it('on still-401 after refresh, calls onUnauthenticated and throws', async () => {
    const refresh = vi.fn().mockResolvedValue('newer-token')
    const onUnauthenticated = vi.fn()
    const { registerAuthBridge, listPageTree } = await import('./api')
    registerAuthBridge({
      getAccessToken: () => 'stale-token',
      refresh,
      onUnauthenticated,
    })
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(JSON.stringify({ error: { code: 'INVALID_ACCESS_TOKEN' } }), {
        status: 401,
        headers: { 'Content-Type': 'application/json' },
      }),
    )
    await expect(listPageTree()).rejects.toThrow()
    expect(onUnauthenticated).toHaveBeenCalledTimes(1)
    registerAuthBridge(null)
  })

  /// Review patch [P10] — single-flight refresh gate. N concurrent
  /// 401s must share ONE refresh round-trip, not call refresh() N
  /// times in parallel (which would false-logout N-1 callers because
  /// of single-use rotation server-side).
  it('coalesces concurrent 401s into a single refresh call (single-flight)', async () => {
    const refresh = vi.fn().mockResolvedValue('shared-new-token')
    const onUnauthenticated = vi.fn()
    const { registerAuthBridge, listPageTree } = await import('./api')
    registerAuthBridge({
      getAccessToken: () => 'stale-token',
      refresh,
      onUnauthenticated,
    })
    let call = 0
    vi.spyOn(globalThis, 'fetch').mockImplementation(() => {
      call += 1
      // First N calls (the parallel original requests) return 401;
      // each retry after refresh succeeds.
      if (call <= 3) {
        return Promise.resolve(
          new Response(JSON.stringify({ error: { code: 'INVALID_ACCESS_TOKEN' } }), {
            status: 401,
            headers: { 'Content-Type': 'application/json' },
          }),
        )
      }
      return Promise.resolve(
        new Response(JSON.stringify([]), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        }),
      )
    })

    // Three concurrent in-flight requests, all hit 401.
    await Promise.all([listPageTree(), listPageTree(), listPageTree()])
    // ONE refresh call total (not three).
    expect(refresh).toHaveBeenCalledTimes(1)
    // No false-logout cascade.
    expect(onUnauthenticated).not.toHaveBeenCalled()
    registerAuthBridge(null)
  })

  it('does not retry more than once (regression gate against retry loops)', async () => {
    const refresh = vi.fn().mockResolvedValue('token-1')
    const { registerAuthBridge, listPageTree } = await import('./api')
    registerAuthBridge({
      getAccessToken: () => 'token-0',
      refresh,
      onUnauthenticated: vi.fn(),
    })
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(JSON.stringify({ error: { code: 'INVALID_ACCESS_TOKEN' } }), {
        status: 401,
        headers: { 'Content-Type': 'application/json' },
      }),
    )
    await expect(listPageTree()).rejects.toThrow()
    // Exactly two fetch calls: original + one retry. No looping.
    expect(fetchSpy).toHaveBeenCalledTimes(2)
    expect(refresh).toHaveBeenCalledTimes(1)
    registerAuthBridge(null)
  })
})

/**
 * Transport-shape regression gate.
 *
 * `createDatabase(parentId)` used to hand `rawFetch` a pre-stringified
 * JSON string. `rawFetch` treats any string as a native fetch body and
 * deliberately leaves `Content-Type` alone for it (so FormData uploads
 * keep their multipart boundary), so the browser stamped
 * `text/plain;charset=UTF-8` and axum's `Option<Json<..>>` extractor
 * answered 415 before the handler ran: the slash-menu "Database" item
 * created nothing at all. Every backend test posted the header by hand,
 * so nothing caught it. This asserts the request the server actually
 * receives.
 */
describe('createDatabase — request shape on the wire', () => {
  afterEach(() => {
    vi.restoreAllMocks()
  })

  async function captureRequest(parentId?: string) {
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(JSON.stringify({ data: { id: 'new-collection' } }), {
        status: 201,
        headers: { 'Content-Type': 'application/json' },
      }),
    )
    const { createDatabase } = await import('./api')
    await createDatabase(parentId)
    const [, init] = fetchSpy.mock.calls[0] as [string, RequestInit]
    return { headers: new Headers(init.headers), body: init.body }
  }

  it('sends parentId as JSON with an application/json content type', async () => {
    const { headers, body } = await captureRequest('page-1')
    expect(headers.get('Content-Type')).toBe('application/json')
    expect(JSON.parse(body as string)).toEqual({ parentId: 'page-1' })
  })

  it('sends no body at all for a root-level database', async () => {
    const { body } = await captureRequest()
    expect(body).toBeUndefined()
  })
})

/**
 * A table resolves the relation targets of ALL its entries in one
 * call; the server refuses more than 200 ids per request. Past that,
 * every chip used to render "Unresolved" because the single request
 * failed as a whole.
 */
describe('getBlocksByIds — more ids than one request accepts', () => {
  const originalWebSocket = globalThis.WebSocket
  beforeEach(() => {
    // @ts-expect-error — minimal stub, enough to satisfy graphql-ws
    globalThis.WebSocket = class {
      close() {}
      addEventListener() {}
      removeEventListener() {}
    }
    vi.resetModules()
  })
  afterEach(() => {
    globalThis.WebSocket = originalWebSocket
    vi.restoreAllMocks()
  })

  it('resolves every id, never sending more than 200 per request', async () => {
    const sizes: number[] = []
    vi.spyOn(globalThis, 'fetch').mockImplementation((_url, init) => {
      const { variables } = JSON.parse(init?.body as string) as {
        variables: { ids: string[] }
      }
      sizes.push(variables.ids.length)
      // Mirror the server: over 200 ids is a validation error.
      const payload =
        variables.ids.length > 200
          ? { errors: [{ message: 'max 200 ids', extensions: { code: 'VALIDATION_ERROR' } }] }
          : {
              data: {
                blocksByIds: variables.ids.map((id) => ({
                  id,
                  type: 'page',
                  properties: { title: id },
                })),
              },
            }
      return Promise.resolve(
        new Response(JSON.stringify(payload), {
          status: 200,
          headers: { 'Content-Type': 'application/graphql-response+json' },
        }),
      )
    })

    const ids = Array.from({ length: 450 }, (_, i) => `id-${i}`)
    const { getBlocksByIds } = await import('./api')
    const blocks = await getBlocksByIds(ids)

    expect(blocks.map((b) => b.id).sort()).toEqual([...ids].sort())
    expect(Math.max(...sizes)).toBeLessThanOrEqual(200)
  })
})

describe('session restore gate', () => {
  it('holds requests until the restore ends, even when opened twice', async () => {
    const { beginSessionRestore, waitForSession } = await import('./api')
    const endFirst = beginSessionRestore()
    const endSecond = beginSessionRestore()
    let released = false
    const waiting = waitForSession().then(() => {
      released = true
    })
    await Promise.resolve()
    expect(released).toBe(false)
    endFirst()
    await waiting
    expect(released).toBe(true)
    endSecond() // a second end is harmless
  })
})

describe('listPageTree — follows the cursor of every page', () => {
  const originalWebSocket = globalThis.WebSocket
  beforeEach(() => {
    // @ts-expect-error — minimal stub, enough to satisfy graphql-ws
    globalThis.WebSocket = class {
      close() {}
      addEventListener() {}
      removeEventListener() {}
    }
    vi.resetModules()
  })
  afterEach(() => {
    globalThis.WebSocket = originalWebSocket
    vi.restoreAllMocks()
  })

  const reply = (data: unknown[], nextCursor: string | null) =>
    Promise.resolve(
      new Response(JSON.stringify({ data, nextCursor }), {
        status: 200,
        headers: { 'Content-Type': 'application/json' },
      }),
    )

  it('gathers every page and reports progress before the last', async () => {
    const urls: string[] = []
    vi.spyOn(globalThis, 'fetch').mockImplementation((url) => {
      const u = String(url)
      urls.push(u)
      if (!u.includes('cursor=')) return reply([{ id: 'a' }], 'c1')
      if (u.includes('cursor=c1')) return reply([{ id: 'b' }], 'c2')
      return reply([{ id: 'c' }], null)
    })
    const { listPageTree } = await import('./api')
    const progress: string[][] = []
    const all = await listPageTree((soFar) => progress.push(soFar.map((b) => b.id)))
    expect(all.map((b) => b.id)).toEqual(['a', 'b', 'c'])
    expect(progress).toEqual([['a'], ['a', 'b']])
    expect(urls).toHaveLength(3)
  })

  it('stops when the server repeats a cursor', async () => {
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockImplementation(() => reply([{ id: 'a' }], 'same'))
    const { listPageTree } = await import('./api')
    const all = await listPageTree()
    expect(all).toHaveLength(2)
    expect(fetchSpy).toHaveBeenCalledTimes(2)
  })
})
