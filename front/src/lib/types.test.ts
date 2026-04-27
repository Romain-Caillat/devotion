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

  // Story 2.6 — `'calendar'` is now a recognized variant; explicit
  // regression gate on the parser's accept-list and clamp behaviour.
  it('parses canonical viewType=calendar', () => {
    const out = parseViewConfig({ viewType: 'calendar' })
    expect(out.viewType).toBe('calendar')
  })

  it('falls back to legacy snake_case view_type=calendar', () => {
    const out = parseViewConfig({ view_type: 'calendar' })
    expect(out.viewType).toBe('calendar')
  })

  it('clamps an arbitrary unknown variant to table', () => {
    // Story 2.8 — Timeline now ships, so the previous "future variant"
    // probe is recycled to a synthetic invalid name.
    expect(parseViewConfig({ viewType: 'foobar' }).viewType).toBe('table')
    expect(parseViewConfig({ viewType: 'banana' }).viewType).toBe('table')
  })

  // Story 2.7 — `'gallery'` is now a recognized variant; explicit
  // regression gate on the parser's accept-list and clamp behaviour.
  it('parses canonical viewType=gallery', () => {
    const out = parseViewConfig({ viewType: 'gallery' })
    expect(out.viewType).toBe('gallery')
  })

  it('falls back to legacy snake_case view_type=gallery', () => {
    const out = parseViewConfig({ view_type: 'gallery' })
    expect(out.viewType).toBe('gallery')
  })

  // Story 2.8 — `'timeline'` is now a recognized variant.
  it('parses canonical viewType=timeline', () => {
    const out = parseViewConfig({ viewType: 'timeline' })
    expect(out.viewType).toBe('timeline')
  })

  it('falls back to legacy snake_case view_type=timeline', () => {
    const out = parseViewConfig({ view_type: 'timeline' })
    expect(out.viewType).toBe('timeline')
  })
})
