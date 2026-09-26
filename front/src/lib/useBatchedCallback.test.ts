import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { renderHook } from '@testing-library/react'
import { useBatchedCallback } from './useBatchedCallback'

describe('useBatchedCallback', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it('runs once for a burst of calls', () => {
    const cb = vi.fn()
    const { result } = renderHook(() => useBatchedCallback(cb, 300, 2000))
    for (let i = 0; i < 50; i++) result.current()
    expect(cb).not.toHaveBeenCalled()
    vi.advanceTimersByTime(300)
    expect(cb).toHaveBeenCalledTimes(1)
  })

  it('still runs during a burst that never pauses', () => {
    const cb = vi.fn()
    const { result } = renderHook(() => useBatchedCallback(cb, 300, 2000))
    // One call every 100 ms for 5 s: the quiet period never comes.
    for (let t = 0; t < 5000; t += 100) {
      result.current()
      vi.advanceTimersByTime(100)
    }
    expect(cb.mock.calls.length).toBeGreaterThanOrEqual(2)
    expect(cb.mock.calls.length).toBeLessThanOrEqual(3)
  })

  it('drops a pending run on unmount', () => {
    const cb = vi.fn()
    const { result, unmount } = renderHook(() => useBatchedCallback(cb, 300, 2000))
    result.current()
    unmount()
    vi.advanceTimersByTime(1000)
    expect(cb).not.toHaveBeenCalled()
  })
})
