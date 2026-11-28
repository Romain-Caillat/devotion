import { afterEach, describe, expect, it, vi } from 'vitest'
import { getAgentTouch } from './api'

function stubFetch(body: unknown) {
  return vi.spyOn(globalThis, 'fetch').mockImplementation(() =>
    Promise.resolve(
      new Response(JSON.stringify(body), {
        status: 200,
        headers: { 'Content-Type': 'application/json' },
      }),
    ),
  )
}

describe('getAgentTouch', () => {
  afterEach(() => vi.restoreAllMocks())

  // Regression: `{ data: null }` came back as the envelope itself, a
  // touch with no date, and the mark took every page down.
  it('says nothing when no agent touched the block', async () => {
    stubFetch({ data: null })
    await expect(getAgentTouch('b1')).resolves.toBeNull()
  })

  it('returns the touch when there is one', async () => {
    const touch = {
      tokenId: 't1',
      agent: 'Claude',
      taskId: 'k1',
      kind: 'created',
      at: '2026-11-28T10:00:00Z',
    }
    stubFetch({ data: touch })
    await expect(getAgentTouch('b1')).resolves.toEqual(touch)
  })
})
