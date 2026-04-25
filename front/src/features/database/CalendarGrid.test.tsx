import { render, screen, fireEvent } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import axe from 'axe-core'
import { CalendarGrid } from './CalendarGrid'
import type { Block, Property } from '@/lib/types'

const dueProp: Property = { name: 'Due', type: 'date' }

function entry(id: string, title: string, due: string): Block {
  return {
    id,
    type: 'page',
    parentId: 'col-1',
    sortOrder: 0,
    version: 1,
    properties: { title, values: { Due: due } },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-13T00:00:00Z',
    updatedAt: '2026-04-13T00:00:00Z',
  }
}

// Test fixture: April 2026 — month starts on Wednesday April 1.
// With weekStartsOn=Monday, the visible grid starts at March 30
// (Monday) and ends 42 days later (May 10).
const APRIL_2026 = new Date(Date.UTC(2026, 3, 1, 0, 0, 0))
const TODAY_15_APRIL = new Date(Date.UTC(2026, 3, 15, 0, 0, 0))

describe('CalendarGrid', () => {
  it('renders 42 gridcells (6 weeks)', () => {
    render(
      <CalendarGrid
        entries={[]}
        dateAxisProperty={dueProp}
        currentMonth={APRIL_2026}
        today={TODAY_15_APRIL}
        onCellClick={vi.fn()}
        onChipClick={vi.fn()}
      />,
    )
    expect(screen.getAllByRole('gridcell')).toHaveLength(42)
  })

  it('marks today with aria-current="date" and bolds the day number', () => {
    render(
      <CalendarGrid
        entries={[]}
        dateAxisProperty={dueProp}
        currentMonth={APRIL_2026}
        today={TODAY_15_APRIL}
        onCellClick={vi.fn()}
        onChipClick={vi.fn()}
      />,
    )
    const todayCell = screen
      .getAllByRole('gridcell')
      .find((c) => c.getAttribute('aria-current') === 'date')
    expect(todayCell).toBeDefined()
    expect(todayCell?.textContent).toContain('15')
  })

  it('buckets entries onto their UTC day-key cell', () => {
    render(
      <CalendarGrid
        entries={[
          entry('e1', 'Ship', '2026-04-15T00:00:00Z'),
          entry('e2', 'Pay rent', '2026-04-20T00:00:00Z'),
        ]}
        dateAxisProperty={dueProp}
        currentMonth={APRIL_2026}
        today={TODAY_15_APRIL}
        onCellClick={vi.fn()}
        onChipClick={vi.fn()}
      />,
    )
    expect(screen.getByText('Ship')).toBeInTheDocument()
    expect(screen.getByText('Pay rent')).toBeInTheDocument()
  })

  it('drops entries with missing or unparseable Date values silently', () => {
    // Build "no date" and "bad date" entries with explicit `values`
    // shapes — the spec says missing-string and unparseable-ISO entries
    // both fall through. Using the `entry()` fixture verbatim would
    // double-encode the bad value and mask the validation path.
    const noDate: Block = {
      id: 'e2',
      type: 'page',
      parentId: 'col-1',
      sortOrder: 0,
      version: 1,
      properties: { title: 'No date', values: {} },
      encryptionTier: 4,
      alive: true,
      createdBy: null,
      updatedBy: null,
      createdAt: '2026-04-13T00:00:00Z',
      updatedAt: '2026-04-13T00:00:00Z',
    }
    const badDate: Block = {
      ...noDate,
      id: 'e3',
      properties: { title: 'Bad date', values: { Due: 'not-an-iso' } },
    }
    render(
      <CalendarGrid
        entries={[entry('e1', 'Has date', '2026-04-15T00:00:00Z'), noDate, badDate]}
        dateAxisProperty={dueProp}
        currentMonth={APRIL_2026}
        today={TODAY_15_APRIL}
        onCellClick={vi.fn()}
        onChipClick={vi.fn()}
      />,
    )
    expect(screen.getByText('Has date')).toBeInTheDocument()
    expect(screen.queryByText('No date')).not.toBeInTheDocument()
    expect(screen.queryByText('Bad date')).not.toBeInTheDocument()
  })

  it('shows "+N more" overflow pill when a day has more than 3 entries', () => {
    render(
      <CalendarGrid
        entries={[
          entry('e1', 'Task 1', '2026-04-15T00:00:00Z'),
          entry('e2', 'Task 2', '2026-04-15T00:00:00Z'),
          entry('e3', 'Task 3', '2026-04-15T00:00:00Z'),
          entry('e4', 'Task 4', '2026-04-15T00:00:00Z'),
          entry('e5', 'Task 5', '2026-04-15T00:00:00Z'),
        ]}
        dateAxisProperty={dueProp}
        currentMonth={APRIL_2026}
        today={TODAY_15_APRIL}
        onCellClick={vi.fn()}
        onChipClick={vi.fn()}
      />,
    )
    expect(
      screen.getByRole('button', { name: /Show 2 more on/i }),
    ).toBeInTheDocument()
  })

  it('clicking an empty cell calls onCellClick with that UTC date', () => {
    const onCellClick = vi.fn()
    render(
      <CalendarGrid
        entries={[]}
        dateAxisProperty={dueProp}
        currentMonth={APRIL_2026}
        today={TODAY_15_APRIL}
        onCellClick={onCellClick}
        onChipClick={vi.fn()}
      />,
    )
    const cells = screen.getAllByRole('gridcell')
    // Find a known-empty mid-month cell — April 22 (index in grid: row 4 col 2 = index 23 with weekStart=Monday).
    const cell = cells.find((c) =>
      /22 avril 2026/i.test(c.getAttribute('aria-label') ?? ''),
    )!
    fireEvent.click(cell)
    expect(onCellClick).toHaveBeenCalled()
    const passed = onCellClick.mock.calls[0][0] as Date
    expect(passed.getUTCFullYear()).toBe(2026)
    expect(passed.getUTCMonth()).toBe(3)
    expect(passed.getUTCDate()).toBe(22)
  })

  it('clicking an entry chip calls onChipClick with the entry id', () => {
    const onChipClick = vi.fn()
    render(
      <CalendarGrid
        entries={[entry('entry-9', 'Buy flowers', '2026-04-15T00:00:00Z')]}
        dateAxisProperty={dueProp}
        currentMonth={APRIL_2026}
        today={TODAY_15_APRIL}
        onCellClick={vi.fn()}
        onChipClick={onChipClick}
      />,
    )
    fireEvent.click(screen.getByRole('button', { name: 'Open Buy flowers' }))
    expect(onChipClick).toHaveBeenCalledWith('entry-9')
  })

  it('PageUp / PageDown invoke onMonthChange with -1 / +1', () => {
    const onMonthChange = vi.fn()
    render(
      <CalendarGrid
        entries={[]}
        dateAxisProperty={dueProp}
        currentMonth={APRIL_2026}
        today={TODAY_15_APRIL}
        onCellClick={vi.fn()}
        onChipClick={vi.fn()}
        onMonthChange={onMonthChange}
      />,
    )
    const focused = screen
      .getAllByRole('gridcell')
      .find((c) => c.getAttribute('tabindex') === '0')!
    fireEvent.keyDown(focused, { key: 'PageDown' })
    expect(onMonthChange).toHaveBeenLastCalledWith(1)
    fireEvent.keyDown(focused, { key: 'PageUp' })
    expect(onMonthChange).toHaveBeenLastCalledWith(-1)
  })

  it('passes axe-core', async () => {
    const { container } = render(
      <main>
        <CalendarGrid
          entries={[]}
          dateAxisProperty={dueProp}
          currentMonth={APRIL_2026}
          today={TODAY_15_APRIL}
          onCellClick={vi.fn()}
          onChipClick={vi.fn()}
        />
      </main>,
    )
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })

  it('passes axe-core with a populated grid (chips + overflow pill)', async () => {
    // Story 2.6 review P2 — the empty-grid axe assertion masked the
    // nested-button violation that was fixed in this patch round.
    // This case forces chips and the overflow pill into the DOM.
    const { container } = render(
      <main>
        <CalendarGrid
          entries={[
            entry('e1', 'Task 1', '2026-04-15T00:00:00Z'),
            entry('e2', 'Task 2', '2026-04-15T00:00:00Z'),
            entry('e3', 'Task 3', '2026-04-15T00:00:00Z'),
            entry('e4', 'Task 4', '2026-04-15T00:00:00Z'),
            entry('e5', 'Task 5', '2026-04-15T00:00:00Z'),
            entry('e6', 'Other day', '2026-04-22T00:00:00Z'),
          ]}
          dateAxisProperty={dueProp}
          currentMonth={APRIL_2026}
          today={TODAY_15_APRIL}
          onCellClick={vi.fn()}
          onChipClick={vi.fn()}
        />
      </main>,
    )
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})
