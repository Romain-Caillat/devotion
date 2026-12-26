import { render, screen } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import { TimelineGrid, LANE_WIDTH_PX, moveByZoomUnits, type TimelineZoom } from './TimelineGrid'
import type { Block, Property } from '@/lib/types'

it('moves by a month or a quarter without losing the day', () => {
  const move = (iso: string, zoom: TimelineZoom, n: number) =>
    moveByZoomUnits(new Date(iso), zoom, n).toISOString().slice(0, 10)
  expect(move('2026-04-15T00:00:00Z', 'month', 1)).toBe('2026-05-15')
  expect(move('2026-01-31T00:00:00Z', 'month', 1)).toBe('2026-02-28')
  expect(move('2026-02-10T00:00:00Z', 'quarter', -1)).toBe('2025-11-10')
  expect(move('2026-04-15T00:00:00Z', 'week', 1)).toBe('2026-04-22')
})

const dateProp: Property = { name: 'Due', type: 'date' }

function entry(id: string, isoDate: string | null, title = 'Entry'): Block {
  const values: Record<string, unknown> | undefined =
    isoDate === null ? undefined : { Due: isoDate }
  return {
    id,
    type: 'page',
    parentId: 'collection-1',
    sortOrder: 0,
    version: 0,
    properties: { title, values },
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-01T00:00:00Z',
    updatedAt: '2026-04-01T00:00:00Z',
  }
}

function setup(zoom: TimelineZoom, entries: Block[]) {
  const onBarClick = vi.fn()
  const onBarDrag = vi.fn()
  const onLaneClick = vi.fn()
  // Build a fixed viewport: 2026-04-01 to 2026-06-01 (covers Day/Week/Month/Quarter cleanly).
  const viewportStart = new Date(Date.UTC(2026, 3, 1))
  const viewportEnd = new Date(Date.UTC(2026, 5, 1))
  const today = new Date(Date.UTC(2026, 3, 15))
  const utils = render(
    <TimelineGrid
      entries={entries}
      dateAxisProperty={dateProp}
      zoom={zoom}
      viewportStart={viewportStart}
      viewportEnd={viewportEnd}
      today={today}
      onBarClick={onBarClick}
      onBarDrag={onBarDrag}
      onLaneClick={onLaneClick}
    />,
  )
  return { ...utils, onBarClick, onBarDrag, onLaneClick }
}

describe('TimelineGrid', () => {
  it('scrolls sideways with a thin scrollbar and room under the last row', () => {
    setup('day', [])
    const scroller = screen.getByTestId('timeline-header').parentElement
    expect(scroller).toHaveClass('overflow-x-auto', '[scrollbar-width:thin]', 'pb-2')
    expect(scroller).not.toHaveClass('scrollbar-hide')
  })

  it('renders the correct number of header tick columns per zoom (Day)', () => {
    setup('day', [])
    // 2026-04-01 → 2026-06-01 inclusive = 62 days.
    const dayHeaders = screen.getAllByTestId('timeline-tick')
    expect(dayHeaders.length).toBeGreaterThanOrEqual(60)
    expect(dayHeaders.length).toBeLessThanOrEqual(63)
  })

  it('Month zoom renders ~3 month ticks for the same window', () => {
    const { unmount } = setup('month', [])
    const monthHeaders = screen.getAllByTestId('timeline-tick')
    // April, May, June.
    expect(monthHeaders).toHaveLength(3)
    unmount()
  })

  it('Week zoom renders one tick per ISO-week start in the viewport', () => {
    const { unmount } = setup('week', [])
    const weekHeaders = screen.getAllByTestId('timeline-tick')
    // 2026-04-01 (Wed) → 2026-06-01 (Mon) = 9 ISO-week starts visible.
    expect(weekHeaders.length).toBeGreaterThanOrEqual(8)
    expect(weekHeaders.length).toBeLessThanOrEqual(10)
    unmount()
  })

  it('Quarter zoom renders one tick per quarter in the viewport', () => {
    const { unmount } = setup('quarter', [])
    const quarterHeaders = screen.getAllByTestId('timeline-tick')
    // 2026-04-01 (Q2) → 2026-06-01 (Q2) = 1 quarter visible.
    expect(quarterHeaders).toHaveLength(1)
    unmount()
  })

  it('positions a bar at the correct left coordinate per zoom (Month)', () => {
    setup('month', [entry('e-1', '2026-05-15T00:00:00Z', 'May entry')])
    const bar = screen.getByRole('button', { name: /May entry/ })
    const item = bar.closest('[role="listitem"]') as HTMLElement
    // viewportStart = April; tickIndex for May = 1; left = 1 * 160px.
    expect(item.style.left).toBe(`${LANE_WIDTH_PX.month}px`)
  })

  it('packs overlapping entries into separate rows (greedy first-fit)', () => {
    // Three entries on the same tick (May 15, May 20, May 25 all snap
    // to May at Month zoom) — should land on rows 0, 1, 2.
    const entries = [
      entry('a', '2026-05-15T00:00:00Z', 'A'),
      entry('b', '2026-05-20T00:00:00Z', 'B'),
      entry('c', '2026-05-25T00:00:00Z', 'C'),
    ]
    setup('month', entries)
    const buttons = screen.getAllByRole('button')
    expect(buttons).toHaveLength(3)
    // Row offsets are 0, 32, 64 px (BAR_HEIGHT 28 + ROW_GAP 4).
    const tops = buttons.map((b) => (b.closest('[role="listitem"]') as HTMLElement).style.top)
    expect(new Set(tops).size).toBe(3)
  })

  it('omits entries with missing or unparseable date values (orphan-safe)', () => {
    const entries = [
      entry('valid', '2026-05-15T00:00:00Z', 'Valid'),
      entry('missing', null, 'Missing date'),
      entry('garbage', 'not-a-date', 'Garbage date'),
    ]
    setup('month', entries)
    expect(screen.getByRole('button', { name: /Valid/ })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Missing date/ })).toBeNull()
    expect(screen.queryByRole('button', { name: /Garbage date/ })).toBeNull()
  })
})
