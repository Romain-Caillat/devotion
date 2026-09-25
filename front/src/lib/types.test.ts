import { describe, it, expect } from 'vitest'
import {
  ALL_WIDGET_TYPES,
  blockRoutePath,
  blockRouteSegment,
  emptyViewConfig,
  findHomeDashboard,
  parseActiveViewType,
  parseCalendarConfig,
  parseDashboardLayout,
  parseMetricsConfig,
  parseTextConfig,
  parseViewConfig,
} from './types'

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

describe('parseActiveViewType (Story 2.9)', () => {
  it('reads canonical activeViewType for each variant', () => {
    expect(parseActiveViewType({ activeViewType: 'table' })).toBe('table')
    expect(parseActiveViewType({ activeViewType: 'kanban' })).toBe('kanban')
    expect(parseActiveViewType({ activeViewType: 'calendar' })).toBe('calendar')
    expect(parseActiveViewType({ activeViewType: 'gallery' })).toBe('gallery')
    expect(parseActiveViewType({ activeViewType: 'timeline' })).toBe('timeline')
  })

  it('clamps an unknown activeViewType string to table', () => {
    expect(parseActiveViewType({ activeViewType: 'foobar' })).toBe('table')
    expect(parseActiveViewType({ activeViewType: 'TABLE' })).toBe('table')
  })

  it('clamps a missing activeViewType to table (pre-2.9 collection)', () => {
    expect(parseActiveViewType({})).toBe('table')
    expect(parseActiveViewType({ schema: [] })).toBe('table')
  })

  it('clamps a non-string activeViewType to table', () => {
    expect(parseActiveViewType({ activeViewType: 42 })).toBe('table')
    expect(parseActiveViewType({ activeViewType: null })).toBe('table')
    expect(parseActiveViewType({ activeViewType: { kind: 'kanban' } })).toBe('table')
  })
})

describe('blockRouteSegment / blockRoutePath (Story 3.1)', () => {
  it('routes pages to /page/:id', () => {
    expect(blockRouteSegment({ type: 'page' })).toBe('page')
    expect(blockRoutePath({ id: 'abc', type: 'page' })).toBe('/page/abc')
  })

  it('routes collections to /database/:id', () => {
    expect(blockRouteSegment({ type: 'collection' })).toBe('database')
    expect(blockRoutePath({ id: 'xyz', type: 'collection' })).toBe('/database/xyz')
  })

  it('routes dashboards to /dashboard/:id', () => {
    expect(blockRouteSegment({ type: 'dashboard' })).toBe('dashboard')
    expect(blockRoutePath({ id: 'home', type: 'dashboard' })).toBe('/dashboard/home')
  })
})

describe('parseDashboardLayout (Story 3.2 + 3.3)', () => {
  const goodEntry = {
    id: '11111111-1111-1111-1111-111111111111',
    type: 'list' as const,
    dataSourceId: '22222222-2222-2222-2222-222222222222',
    x: 0,
    y: 0,
    w: 2,
    h: 2,
    config: {},
  }

  it('accepts the empty array (Story 3.1 seed compat)', () => {
    expect(parseDashboardLayout({ layout: [] })).toEqual([])
    // Missing key — also empty (defensive default).
    expect(parseDashboardLayout({})).toEqual([])
  })

  it('accepts a well-formed array of WidgetLayoutEntry', () => {
    const out = parseDashboardLayout({ layout: [goodEntry] })
    expect(out).toHaveLength(1)
    expect(out[0]).toEqual(goodEntry)
  })

  it('filters out malformed entries while keeping good ones', () => {
    const layout = [
      goodEntry,
      // Wrong type — string instead of WidgetType.
      { ...goodEntry, id: 'b', type: 'unknown' },
      // Missing geometry — silently dropped (NOT thrown).
      { id: 'c', type: 'text', dataSourceId: null },
      // Number instead of object — dropped.
      42,
      // Wrong dataSourceId shape (boolean) — dropped.
      { ...goodEntry, id: 'd', dataSourceId: true },
    ]
    const out = parseDashboardLayout({ layout })
    expect(out).toEqual([goodEntry])
  })

  it('exposes all four widget type ids in WIDGET_TYPE_DEFS', () => {
    expect(ALL_WIDGET_TYPES).toEqual(['list', 'metrics', 'calendar', 'text'])
  })

  // ---- Story 3.3: backward-compat + config-shape coercion ----

  it('coerces a missing config field to {} (Story 3.2 row backwards-compat)', () => {
    // A pre-3.3 row on disk lacks the `config` key on the wire. The
    // parser keeps the entry and fills in `{}` instead of dropping it.
    const legacy = {
      id: 'aa',
      type: 'list' as const,
      dataSourceId: 'bb',
      x: 0,
      y: 0,
      w: 2,
      h: 2,
    }
    const out = parseDashboardLayout({ layout: [legacy] })
    expect(out).toHaveLength(1)
    expect(out[0].config).toEqual({})
  })

  it('coerces a non-object config to {} without dropping the entry', () => {
    const weird = { ...goodEntry, config: 'oops' as unknown }
    const out = parseDashboardLayout({ layout: [weird] })
    expect(out).toHaveLength(1)
    expect(out[0].config).toEqual({})
  })

  it('preserves a well-formed config object verbatim', () => {
    const metrics = {
      id: 'm1',
      type: 'metrics' as const,
      dataSourceId: 'col1',
      x: 0,
      y: 0,
      w: 1,
      h: 2,
      config: { aggregate: 'sum', property: 'Amount' },
    }
    const out = parseDashboardLayout({ layout: [metrics] })
    expect(out[0].config).toEqual({ aggregate: 'sum', property: 'Amount' })
  })
})

describe('parseTextConfig (Story 3.3)', () => {
  it('returns the markdown string when present', () => {
    expect(parseTextConfig({ markdown: 'hello' })).toEqual({ markdown: 'hello' })
  })
  it('defaults to empty string on shape drift', () => {
    expect(parseTextConfig(null)).toEqual({ markdown: '' })
    expect(parseTextConfig({})).toEqual({ markdown: '' })
    expect(parseTextConfig({ markdown: 42 })).toEqual({ markdown: '' })
  })
})

describe('parseMetricsConfig (Story 3.3)', () => {
  it('parses count + null property', () => {
    expect(parseMetricsConfig({ aggregate: 'count', property: null })).toEqual({
      aggregate: 'count',
      property: null,
    })
  })
  it('parses sum + property string', () => {
    expect(parseMetricsConfig({ aggregate: 'sum', property: 'Amount' })).toEqual({
      aggregate: 'sum',
      property: 'Amount',
    })
  })
  it('coerces unknown aggregate to count', () => {
    expect(parseMetricsConfig({ aggregate: 'wat', property: 'X' })).toEqual({
      aggregate: 'count',
      property: null,
    })
  })
  it('forces property=null when aggregate=count even on stale data', () => {
    expect(parseMetricsConfig({ aggregate: 'count', property: 'Ghost' })).toEqual({
      aggregate: 'count',
      property: null,
    })
  })
})

describe('parseCalendarConfig (Story 3.3)', () => {
  it('returns the dateProperty string when set', () => {
    expect(parseCalendarConfig({ dateProperty: 'Due' })).toEqual({ dateProperty: 'Due' })
  })
  it('defaults to null on shape drift', () => {
    expect(parseCalendarConfig(null)).toEqual({ dateProperty: null })
    expect(parseCalendarConfig({ dateProperty: 42 })).toEqual({ dateProperty: null })
    expect(parseCalendarConfig({ dateProperty: '' })).toEqual({ dateProperty: null })
  })
})

describe('findHomeDashboard (dashboards/set-home-screen)', () => {
  it('picks the first dashboard in tree order, skipping other kinds', () => {
    const pages = [
      { id: 'p', type: 'page' as const, createdBy: null },
      { id: 'd1', type: 'dashboard' as const, createdBy: null },
      { id: 'd2', type: 'dashboard' as const, createdBy: null },
    ]
    expect(findHomeDashboard(pages)?.id).toBe('d1')
  })

  it("prefers the viewer's own dashboard over one shared with them", () => {
    const pages = [
      { id: 'shared', type: 'dashboard' as const, createdBy: 'someone-else' },
      { id: 'mine', type: 'dashboard' as const, createdBy: 'me' },
    ]
    expect(findHomeDashboard(pages, 'me')?.id).toBe('mine')
    // No own dashboard: the shared one is still home.
    expect(findHomeDashboard(pages, 'nobody')?.id).toBe('shared')
  })

  it('returns undefined when there is no dashboard', () => {
    expect(
      findHomeDashboard([{ id: 'p', type: 'page' as const, createdBy: null }]),
    ).toBeUndefined()
  })
})
