import { describe, it, expect } from 'vitest'
import { renderHook } from '@testing-library/react'
import { useSingleFlight } from './useSingleFlight'

describe('useSingleFlight', () => {
  it('lets every run finish and runs once more after a burst', async () => {
    const resolvers: Array<() => void> = []
    let started = 0
    let finished = 0
    const task = () => {
      started++
      return new Promise<void>((r) => resolvers.push(r)).then(() => {
        finished++
      })
    }
    const { result } = renderHook(() => useSingleFlight(task))
    result.current()
    // Changes keep arriving while the first load is slow.
    for (let i = 0; i < 20; i++) result.current()
    expect(started).toBe(1)
    resolvers[0]()
    await new Promise((r) => setTimeout(r, 0))
    expect(finished).toBe(1)
    expect(started).toBe(2)
    resolvers[1]()
    await new Promise((r) => setTimeout(r, 0))
    expect(finished).toBe(2)
    expect(started).toBe(2)
  })

  it('keeps going after a failed run', async () => {
    let calls = 0
    const { result } = renderHook(() =>
      useSingleFlight(() => {
        calls++
        return calls === 1 ? Promise.reject(new Error('x')) : Promise.resolve()
      }),
    )
    result.current()
    result.current()
    await new Promise((r) => setTimeout(r, 0))
    expect(calls).toBe(2)
  })
})
