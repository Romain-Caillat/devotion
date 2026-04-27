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

  it('getDefaultCollectionView hits the network on every call', async () => {
    const fetchSpy = stubFetch({
      data: {
        defaultCollectionView: {
          id: 'view-1',
          type: 'collection-view',
          parentId: 'col-1',
          properties: { viewType: 'table' },
        },
      },
    })

    const { getDefaultCollectionView } = await import('./api')
    await getDefaultCollectionView('col-1')
    await getDefaultCollectionView('col-1')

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
