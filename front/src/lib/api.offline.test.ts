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
