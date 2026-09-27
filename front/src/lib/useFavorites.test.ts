import { describe, it, expect, beforeEach } from 'vitest'
import { act, renderHook } from '@testing-library/react'
import { useFavorites } from './useFavorites'

beforeEach(() => localStorage.clear())

describe('useFavorites (access/account-menu)', () => {
  it('keeps each account its own favorites on a shared browser', () => {
    const { result, rerender } = renderHook(({ id }) => useFavorites(id), {
      initialProps: { id: 'alice' as string | null },
    })
    act(() => result.current.toggleFavorite('p1'))
    expect(result.current.favorites).toEqual(['p1'])

    rerender({ id: 'bob' })
    expect(result.current.favorites).toEqual([])
    act(() => result.current.toggleFavorite('p2'))

    rerender({ id: 'alice' })
    expect(result.current.favorites).toEqual(['p1'])
  })

  it('shows nothing while signed out', () => {
    localStorage.setItem('devotion:favorites:alice', JSON.stringify(['p1']))
    const { result } = renderHook(() => useFavorites(null))
    expect(result.current.favorites).toEqual([])
  })

  it('gives favorites saved before accounts were separated to the first person, once', () => {
    localStorage.setItem('devotion:favorites', JSON.stringify(['old']))
    const { result, rerender } = renderHook(({ id }) => useFavorites(id), {
      initialProps: { id: 'alice' },
    })
    expect(result.current.favorites).toEqual(['old'])
    rerender({ id: 'bob' })
    expect(result.current.favorites).toEqual([])
  })
})
