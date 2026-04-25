import { describe, it, expect } from 'vitest'
import { emptyViewConfig, parseViewConfig } from './types'

describe('parseViewConfig (Story 2.5 review M5)', () => {
  it('parses canonical camelCase viewType', () => {
    const out = parseViewConfig({ viewType: 'kanban' })
    expect(out.viewType).toBe('kanban')
  })

  it('falls back to legacy snake_case view_type', () => {
    // Pre-migration rows on disk still carry `view_type` until migration
    // 005 has run. The frontend tolerates both during the migration window.
    const out = parseViewConfig({ view_type: 'kanban' })
    expect(out.viewType).toBe('kanban')
  })

  it('clamps an unknown viewType string to table', () => {
    const out = parseViewConfig({ viewType: 'ufo' })
    expect(out.viewType).toBe('table')
  })

  it('returns table when viewType is missing entirely', () => {
    const out = parseViewConfig({})
    expect(out.viewType).toBe('table')
  })

  it('emptyViewConfig() returns the default Table shape', () => {
    expect(emptyViewConfig()).toEqual({
      viewType: 'table',
      filters: [],
      sorts: [],
      groupBy: null,
    })
  })
})
