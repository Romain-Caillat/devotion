import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { Block } from '@/lib/types'
import {
  getPolicy,
  onPolicyChanged,
  purgeLocalReadCache,
  registerPurgeHandler,
  rememberCollections,
  resetPoliciesForTests,
  setPolicy,
} from './policy'

vi.mock('@/lib/api', () => ({ setOfflinePolicy: vi.fn() }))

const db = (id: string, offline?: string) =>
  ({ id, type: 'collection', properties: offline ? { offline } : {} }) as Pick<Block, 'id' | 'type' | 'properties'>

describe('offline policy (platform/work-offline)', () => {
  beforeEach(() => resetPoliciesForTests())

  it('is "visited" when a database never chose, or is unknown here', () => {
    rememberCollections([db('a'), db('b', 'bogus')])
    expect(getPolicy('a')).toBe('visited')
    expect(getPolicy('b')).toBe('visited')
    expect(getPolicy('unseen')).toBe('visited')
  })

  it('reports a real change only, never a first sighting', () => {
    const changed = vi.fn()
    onPolicyChanged(changed)
    rememberCollections([db('a', 'always'), { id: 'p', type: 'page', properties: { offline: 'never' } }])
    expect(changed).not.toHaveBeenCalled()
    expect(getPolicy('p')).toBe('visited')
    rememberCollections([db('a', 'always')])
    setPolicy('a', 'never')
    expect(changed).toHaveBeenCalledExactlyOnceWith('a', 'never', 'always')
  })

  it('clears through the registered handler, and does nothing without one', async () => {
    await expect(purgeLocalReadCache()).resolves.toBeUndefined()
    const purge = vi.fn()
    const unregister = registerPurgeHandler(purge)
    await purgeLocalReadCache()
    unregister()
    await purgeLocalReadCache()
    expect(purge).toHaveBeenCalledTimes(1)
  })
})
