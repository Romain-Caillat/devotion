import { afterEach, describe, expect, it, vi } from 'vitest'
import { CONSOLE_BUFFER_SIZE, getConsoleEntries, installConsoleBuffer, uninstallConsoleBuffer } from './consoleBuffer'

afterEach(() => uninstallConsoleBuffer())

describe('console buffer', () => {
  it('keeps the latest errors and warnings and still prints them', () => {
    const printed = vi.fn()
    const original = console.error
    console.error = printed
    try {
      installConsoleBuffer()
      installConsoleBuffer() // a second install does not double-wrap
      for (let i = 0; i < CONSOLE_BUFFER_SIZE + 5; i++) console.error('failure', i)
      console.warn(new Error('careful'))
      const entries = getConsoleEntries()
      expect(entries).toHaveLength(CONSOLE_BUFFER_SIZE)
      expect(entries[0].message).toBe('failure 6')
      expect(entries.at(-1)).toMatchObject({ level: 'warn', message: expect.stringContaining('Error: careful') })
      expect(printed).toHaveBeenCalledTimes(CONSOLE_BUFFER_SIZE + 5)
      uninstallConsoleBuffer()
      expect(console.error).toBe(printed)
    } finally {
      console.error = original
    }
  })

  it('keeps nothing until installed', () => {
    const spy = vi.spyOn(console, 'error').mockImplementation(() => {})
    console.error('before')
    expect(getConsoleEntries()).toEqual([])
    spy.mockRestore()
  })
})
