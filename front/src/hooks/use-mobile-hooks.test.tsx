import { renderHook } from '@testing-library/react'
import { afterEach, describe, expect, it } from 'vitest'
import { stubViewport } from '@/test-fixtures'
import { useIsMobile } from './use-is-mobile'
import { activatorClientY } from './use-drag-sensors'

describe('useIsMobile', () => {
  let restore: (() => void) | null = null
  afterEach(() => {
    restore?.()
    restore = null
  })

  it('reports desktop when matchMedia is unavailable (jsdom, old webviews)', () => {
    expect(typeof window.matchMedia).toBe('undefined')
    const { result } = renderHook(() => useIsMobile())
    expect(result.current).toBe(false)
  })

  it('reports a phone on the very first render, before any effect runs', () => {
    restore = stubViewport(true)
    const { result } = renderHook(() => useIsMobile())
    expect(result.current).toBe(true)
  })

  it('reports desktop above the breakpoint', () => {
    restore = stubViewport(false)
    const { result } = renderHook(() => useIsMobile())
    expect(result.current).toBe(false)
  })
})

describe('activatorClientY', () => {
  it('reads the mouse position', () => {
    expect(activatorClientY(new MouseEvent('mousedown', { clientY: 42 }))).toBe(42)
  })

  it('reads the first finger of a touch', () => {
    // jsdom has TouchEvent but no Touch constructor.
    const touch = { identifier: 1, clientY: 17 } as unknown as Touch
    expect(activatorClientY(new TouchEvent('touchstart', { touches: [touch] }))).toBe(17)
  })
})
