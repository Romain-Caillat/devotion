import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { gql } from 'urql'

/**
 * Regression test — pin urql's HTTP method to POST.
 *
 * `@urql/core` v5 changed its default `preferGetMethod` from `false` to
 * `"within-url-limit"`, which means small queries (under ~2 KB of URL
 * length) get sent as `GET /api/graphql?query=...`. Our backend serves
 * the GraphiQL playground on `GET /api/graphql`, so a query sent as GET
 * comes back as `text/html` (the playground page), urql fails to parse
 * it as JSON, and the raw HTML bubbles up as a network-error message
 * displayed in the UI.
 *
 * This test stubs `fetch` and fires a real query through the configured
 * `graphqlClient` to assert that the outbound request is POST. If the
 * default ever flips again or someone deletes the `preferGetMethod: false`
 * line in `graphql.ts`, this test will fail immediately.
 */
describe('graphqlClient', () => {
  // graphql.ts constructs a wsClient at module load, which tries to open
  // a WebSocket. jsdom's WebSocket implementation throws synchronously
  // for non-http URLs, so stub it out before the module is imported.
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
  })
  afterEach(() => {
    globalThis.WebSocket = originalWebSocket
    vi.restoreAllMocks()
  })

  it('sends queries as POST, never GET (regression for urql v5 default change)', async () => {
    // Stub fetch to capture the outbound request without making a real
    // network call. Return a valid GraphQL JSON envelope so urql resolves
    // cleanly.
    const fetchSpy = vi
      .spyOn(globalThis, 'fetch')
      .mockResolvedValue(
        new Response(
          JSON.stringify({ data: { block: { id: 'x', type: 'page' } } }),
          {
            status: 200,
            headers: { 'Content-Type': 'application/graphql-response+json' },
          },
        ),
      )

    // Import the module fresh (after the WebSocket stub is in place) so
    // the Client is constructed with our mocks active.
    const { graphqlClient } = await import('./graphql')

    const Q = gql`
      query Block($id: ID!) {
        block(id: $id) {
          id
          type
        }
      }
    `
    await graphqlClient.query(Q, { id: 'x' }).toPromise()

    expect(fetchSpy).toHaveBeenCalled()
    const [url, init] = fetchSpy.mock.calls[0]!
    expect(init?.method).toBe('POST')
    // URL must NOT carry query params — that's the telltale sign of a
    // GET fallback serializing the GraphQL document into the query string.
    expect(typeof url === 'string' ? url : url.toString()).not.toMatch(/\?query=/)
    // And the body must be a JSON envelope containing the query.
    expect(typeof init?.body).toBe('string')
    expect(init?.body as string).toContain('"query"')
  })

  // The server refuses anonymous GraphQL requests: a signed-in user's
  // queries must carry their access token, and the guest surface must
  // keep sending its share token instead (the link's scope, not the
  // signed-in user's own grants).
  describe('identity on outbound requests', () => {
    const Q = gql`
      query Block($id: ID!) {
        block(id: $id) {
          id
          type
        }
      }
    `
    function stubFetch() {
      return vi.spyOn(globalThis, 'fetch').mockImplementation(() =>
        Promise.resolve(
          new Response(JSON.stringify({ data: { block: { id: 'x', type: 'page' } } }), {
            status: 200,
            headers: { 'Content-Type': 'application/graphql-response+json' },
          }),
        ),
      )
    }
    function sentHeaders(spy: ReturnType<typeof stubFetch>): Headers {
      const init = spy.mock.calls[0]![1]
      return new Headers(init?.headers)
    }

    beforeEach(() => {
      vi.resetModules()
    })

    it('sends the signed-in user access token as a Bearer header', async () => {
      const fetchSpy = stubFetch()
      const { registerAuthBridge } = await import('./api')
      registerAuthBridge({
        getAccessToken: () => 'user-token',
        refresh: async () => null,
        onUnauthenticated: () => {},
      })
      const { graphqlClient } = await import('./graphql')

      await graphqlClient.query(Q, { id: 'x' }, { requestPolicy: 'network-only' }).toPromise()

      expect(sentHeaders(fetchSpy).get('Authorization')).toBe('Bearer user-token')
      registerAuthBridge(null)
    })

    it('renews an expired access token once and retries the query', async () => {
      const fetchSpy = vi
        .spyOn(globalThis, 'fetch')
        .mockResolvedValueOnce(new Response('', { status: 401 }))
        .mockResolvedValueOnce(
          new Response(JSON.stringify({ data: { block: { id: 'x', type: 'page' } } }), {
            status: 200,
            headers: { 'Content-Type': 'application/graphql-response+json' },
          }),
        )
      const onUnauthenticated = vi.fn()
      const { registerAuthBridge } = await import('./api')
      registerAuthBridge({
        getAccessToken: () => 'expired-token',
        refresh: async () => 'fresh-token',
        onUnauthenticated,
      })
      const { graphqlClient } = await import('./graphql')

      const result = await graphqlClient
        .query(Q, { id: 'x' }, { requestPolicy: 'network-only' })
        .toPromise()

      expect(fetchSpy).toHaveBeenCalledTimes(2)
      const retryHeaders = new Headers(fetchSpy.mock.calls[1]![1]?.headers)
      expect(retryHeaders.get('Authorization')).toBe('Bearer fresh-token')
      expect(result.data).toEqual({ block: { id: 'x', type: 'page' } })
      expect(onUnauthenticated).not.toHaveBeenCalled()
      registerAuthBridge(null)
    })

    it('sends only the share token on the guest surface, even when signed in', async () => {
      const fetchSpy = stubFetch()
      const { registerAuthBridge } = await import('./api')
      registerAuthBridge({
        getAccessToken: () => 'user-token',
        refresh: async () => null,
        onUnauthenticated: () => {},
      })
      const { graphqlClient, setGuestToken } = await import('./graphql')
      setGuestToken('share-token')

      await graphqlClient.query(Q, { id: 'x' }, { requestPolicy: 'network-only' }).toPromise()

      const headers = sentHeaders(fetchSpy)
      expect(headers.get('X-Share-Token')).toBe('share-token')
      expect(headers.get('Authorization')).toBeNull()
      setGuestToken(null)
      registerAuthBridge(null)
    })
  })
})
