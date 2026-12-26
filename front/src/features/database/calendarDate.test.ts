import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { moveToDay } from './calendarDate'

describe('moveToDay', () => {
  beforeEach(() => void vi.stubEnv('TZ', 'Europe/Paris'))
  afterEach(() => void vi.unstubAllEnvs())

  it.each([
    ['a plain day stays a plain day', '2026-04-10T00:00:00Z', '2026-04-12T00:00:00Z', '2026-04-12T00:00:00Z'],
    ['a time is kept', '2026-04-10T06:25:00Z', '2026-04-12T00:00:00Z', '2026-04-12T06:25:00Z'],
    ['a time with an offset is kept', '2026-04-10T08:25:00+02:00', '2026-04-09T00:00:00Z', '2026-04-09T06:25:00Z'],
    // 08:25 in Paris before and after the clocks change on 29 March.
    ['the clock time survives daylight saving', '2026-03-28T07:25:00Z', '2026-03-30T00:00:00Z', '2026-03-30T06:25:00Z'],
    ['no date yet takes the day', undefined, '2026-04-12T00:00:00Z', '2026-04-12T00:00:00Z'],
  ])('%s', (_, current, day, expected) => {
    expect(moveToDay(current, day)).toBe(expected)
  })
})
