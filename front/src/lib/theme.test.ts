import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { applyTheme, getThemeChoice, setThemeChoice } from './theme'

function mockSystemDark(dark: boolean) {
  vi.stubGlobal('matchMedia', () => ({ matches: dark, addEventListener: () => {} }))
}

describe('theme', () => {
  beforeEach(() => localStorage.clear())
  afterEach(() => {
    vi.unstubAllGlobals()
    document.documentElement.classList.remove('dark')
  })

  it('follows the system until a choice is made', () => {
    mockSystemDark(true)
    expect(getThemeChoice()).toBe('system')
    applyTheme()
    expect(document.documentElement.classList.contains('dark')).toBe(true)
  })

  it('a light or dark choice wins over the system and is remembered', () => {
    mockSystemDark(true)
    setThemeChoice('light')
    expect(document.documentElement.classList.contains('dark')).toBe(false)
    expect(getThemeChoice()).toBe('light')
    mockSystemDark(false)
    setThemeChoice('dark')
    expect(document.documentElement.classList.contains('dark')).toBe(true)
  })
})
