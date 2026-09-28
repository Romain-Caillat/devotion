import { describe, expect, it, vi } from 'vitest'

// The client adds `__typename` to every object it returns: a cursor
// sent back as it came would be refused as `ChangeCursorInput`.
const calls = vi.hoisted(() => [] as Array<Record<string, unknown>>)
vi.mock('../graphql', () => ({
  graphqlClient: {
    query: (_q: unknown, variables: Record<string, unknown>) => ({
      toPromise: async () => {
        calls.push(variables)
        const cursor = { __typename: 'ChangeCursor', updatedAt: '2026-09-28T10:00:00Z', id: 'e9' }
        return {
          data: {
            changedSince: {
              __typename: 'ChangedBlocks',
              blocks: [],
              nextCursor: calls.length === 1 ? cursor : null,
              resumeFrom: cursor,
            },
          },
        }
      },
    }),
  },
}))

import { serverTransport, type ChangeCursor } from './sync'

describe('sync server transport (platform/work-offline)', () => {
  it('hands cursors back without what the client added', async () => {
    const first = await serverTransport.changedSince('c1', null)
    expect(first.nextCursor).toEqual({ updatedAt: '2026-09-28T10:00:00Z', id: 'e9' })
    await serverTransport.changedSince('c1', { ...first.nextCursor!, __typename: 'ChangeCursor' } as ChangeCursor)
    expect(Object.keys(calls[1].after as object).sort()).toEqual(['id', 'updatedAt'])
    expect(first.resumeFrom).toEqual({ updatedAt: '2026-09-28T10:00:00Z', id: 'e9' })
  })
})
