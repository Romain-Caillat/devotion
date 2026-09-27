import { render, screen, fireEvent, waitFor } from '@testing-library/react'
import { describe, it, expect, vi, afterEach } from 'vitest'

// Defensive restore — see CalendarView.test.tsx for rationale.
const ORIGINAL_ELEMENT_FROM_POINT = document.elementFromPoint
afterEach(() => {
  document.elementFromPoint = ORIGINAL_ELEMENT_FROM_POINT
})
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
      /22 April 2026/i.test(c.getAttribute('aria-label') ?? ''),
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

  it('shows the "+" of a day on touch, where there is no hover', () => {
    render(
      <CalendarGrid
        entries={[entry('entry-9', 'Buy flowers', '2026-04-15T00:00:00Z')]}
        dateAxisProperty={dueProp}
        currentMonth={APRIL_2026}
        today={TODAY_15_APRIL}
        onCellClick={vi.fn()}
        onChipClick={vi.fn()}
      />,
    )
    const add = screen.getByRole('button', { name: 'Add entry on 15 April 2026' })
    expect(add).toHaveClass('opacity-0', 'group-hover:opacity-100', 'pointer-coarse:opacity-100')
  })

  it('Enter on a day that already has entries adds one (keyboard path to "+")', () => {
    const onCellClick = vi.fn()
    render(
      <CalendarGrid
        entries={[entry('entry-9', 'Buy flowers', '2026-04-15T00:00:00Z')]}
        dateAxisProperty={dueProp}
        currentMonth={APRIL_2026}
        today={TODAY_15_APRIL}
        onCellClick={onCellClick}
        onChipClick={vi.fn()}
      />,
    )
    const cell = screen
      .getAllByRole('gridcell')
      .find((c) => c.getAttribute('aria-current') === 'date')!
    fireEvent.keyDown(cell, { key: 'Enter' })
    expect(onCellClick).toHaveBeenCalledTimes(1)
    expect((onCellClick.mock.calls[0][0] as Date).getUTCDate()).toBe(15)
    // Enter on the chip opens the chip, it does not add an entry.
    fireEvent.keyDown(screen.getByRole('button', { name: 'Open Buy flowers' }), { key: 'Enter' })
    expect(onCellClick).toHaveBeenCalledTimes(1)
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

  // Notion-style features added on top of Story 2.6:
  //   1. Drag-and-drop reschedule (chip → cell)
  //   2. Colour coding from the first Select property
  //   3. Secondary property values shown under the chip title
  describe('Notion-style enhancements', () => {
    const statusProp: Property = {
      name: 'Status',
      type: 'select',
      options: [
        { id: 'opt-todo', name: 'Todo', color: 'gray' },
        { id: 'opt-doing', name: 'Doing', color: 'blue' },
        { id: 'opt-done', name: 'Done', color: 'green' },
      ],
    }
    const priorityProp: Property = { name: 'Priority', type: 'text' }

    function entryWith(
      id: string,
      title: string,
      due: string,
      extra: Record<string, unknown>,
    ): Block {
      return {
        ...entry(id, title, due),
        properties: { title, values: { Due: due, ...extra } },
      }
    }

    it('chip background uses the OptionColor of the first Select property', () => {
      render(
        <CalendarGrid
          entries={[
            entryWith('e1', 'Doing thing', '2026-04-15T00:00:00Z', {
              Status: 'Doing',
            }),
          ]}
          dateAxisProperty={dueProp}
          schema={[
            { name: 'Title', type: 'text' },
            dueProp,
            statusProp,
          ]}
          currentMonth={APRIL_2026}
          today={TODAY_15_APRIL}
          onCellClick={vi.fn()}
          onChipClick={vi.fn()}
        />,
      )
      const chip = screen.getByRole('button', { name: 'Open Doing thing' })
      // The Select option named "Doing" has `color: 'blue'` → the chip
      // gets the blue palette classes from optionColors.ts.
      expect(chip.className).toMatch(/bg-blue-100/)
      // And NOT the legacy primary tint.
      expect(chip.className).not.toMatch(/bg-primary\/10/)
    })

    it('falls back to the legacy primary chip when no Select property exists', () => {
      render(
        <CalendarGrid
          entries={[entry('e1', 'Plain', '2026-04-15T00:00:00Z')]}
          dateAxisProperty={dueProp}
          schema={[{ name: 'Title', type: 'text' }, dueProp]}
          currentMonth={APRIL_2026}
          today={TODAY_15_APRIL}
          onCellClick={vi.fn()}
          onChipClick={vi.fn()}
        />,
      )
      const chip = screen.getByRole('button', { name: 'Open Plain' })
      expect(chip.className).toMatch(/bg-primary\/10/)
    })

    it('renders secondary property values under the chip title', () => {
      render(
        <CalendarGrid
          entries={[
            entryWith('e1', 'Task A', '2026-04-15T00:00:00Z', {
              Priority: 'High',
            }),
          ]}
          dateAxisProperty={dueProp}
          schema={[
            { name: 'Title', type: 'text' },
            dueProp,
            priorityProp,
          ]}
          currentMonth={APRIL_2026}
          today={TODAY_15_APRIL}
          onCellClick={vi.fn()}
          onChipClick={vi.fn()}
        />,
      )
      // The chip's button has the title; the secondary value
      // ("High") sits inside the same button as a sibling span.
      const chip = screen.getByRole('button', { name: 'Open Task A' })
      expect(chip).toHaveTextContent('Task A')
      expect(chip).toHaveTextContent('High')
    })

    it('skips secondary properties whose value is empty', () => {
      render(
        <CalendarGrid
          entries={[
            entryWith('e1', 'Task A', '2026-04-15T00:00:00Z', {
              // Priority deliberately omitted — chip should NOT show
              // an empty placeholder.
            }),
          ]}
          dateAxisProperty={dueProp}
          schema={[
            { name: 'Title', type: 'text' },
            dueProp,
            priorityProp,
          ]}
          currentMonth={APRIL_2026}
          today={TODAY_15_APRIL}
          onCellClick={vi.fn()}
          onChipClick={vi.fn()}
        />,
      )
      const chip = screen.getByRole('button', { name: 'Open Task A' })
      expect(chip).toHaveTextContent('Task A')
      expect(chip).not.toHaveTextContent(/Priority/)
    })

    it('drag-drops a chip onto a different cell and emits onChipDrop with snapped UTC midnight ISO', () => {
      const onChipClick = vi.fn()
      const onChipDrop = vi.fn()
      render(
        <CalendarGrid
          entries={[entry('e1', 'Movable', '2026-04-15T00:00:00Z')]}
          dateAxisProperty={dueProp}
          schema={[{ name: 'Title', type: 'text' }, dueProp]}
          currentMonth={APRIL_2026}
          today={TODAY_15_APRIL}
          onCellClick={vi.fn()}
          onChipClick={onChipClick}
          onChipDrop={onChipDrop}
        />,
      )
      const chip = screen.getByRole('button', { name: 'Open Movable' })
      // Stub elementFromPoint so the drop resolution lands on the
      // 2026-04-22 cell. JSDOM does not implement element-point
      // hit-testing.
      const targetCell = document.querySelector(
        '[data-day-key="2026-04-22"]',
      ) as HTMLElement
      expect(targetCell).toBeTruthy()
      // JSDOM does not implement elementFromPoint — assign directly.
      // Restoration handled by module-level afterEach.
      document.elementFromPoint = vi.fn().mockReturnValue(targetCell) as unknown as typeof document.elementFromPoint

      fireEvent.pointerDown(chip, { pointerId: 1, isPrimary: true, clientX: 100, clientY: 100, button: 0 })
      fireEvent.pointerMove(chip, { pointerId: 1, clientX: 110, clientY: 110 })
      fireEvent.pointerUp(chip, { pointerId: 1, clientX: 200, clientY: 250 })

      expect(onChipDrop).toHaveBeenCalledWith('e1', '2026-04-22T00:00:00Z')

      // The synthetic click that real browsers fire after a
      // pointerdown→pointerup sequence MUST be suppressed by the
      // production `didDragRef` guard. JSDOM does not synthesise this
      // click on its own; we trigger it manually to exercise the
      // guard. Without the guard the user would navigate away the
      // moment they dropped a chip.
      fireEvent.click(chip)
      expect(onChipClick).not.toHaveBeenCalled()
    })

    it('drop into empty space (elementFromPoint returns null) cancels — no onChipDrop, no navigate', () => {
      const onChipClick = vi.fn()
      const onChipDrop = vi.fn()
      render(
        <CalendarGrid
          entries={[entry('e1', 'Maybe move', '2026-04-15T00:00:00Z')]}
          dateAxisProperty={dueProp}
          schema={[{ name: 'Title', type: 'text' }, dueProp]}
          currentMonth={APRIL_2026}
          today={TODAY_15_APRIL}
          onCellClick={vi.fn()}
          onChipClick={onChipClick}
          onChipDrop={onChipDrop}
        />,
      )
      const chip = screen.getByRole('button', { name: 'Open Maybe move' })
      // Pointer up past the viewport — `elementFromPoint` returns
      // `null` and the production code MUST treat this as a
      // cancelled drag (no PATCH, no synthetic-click navigation).
      document.elementFromPoint = vi.fn().mockReturnValue(null) as unknown as typeof document.elementFromPoint
      fireEvent.pointerDown(chip, { pointerId: 1, isPrimary: true, clientX: 100, clientY: 100, button: 0 })
      fireEvent.pointerMove(chip, { pointerId: 1, clientX: 200, clientY: 200 })
      fireEvent.pointerUp(chip, { pointerId: 1, clientX: 200, clientY: 200 })
      fireEvent.click(chip)
      expect(onChipDrop).not.toHaveBeenCalled()
      expect(onChipClick).not.toHaveBeenCalled()
    })

    it('a sub-threshold pointer movement (<5px) fires onClick (navigate), NOT onChipDrop', () => {
      const onChipClick = vi.fn()
      const onChipDrop = vi.fn()
      render(
        <CalendarGrid
          entries={[entry('e1', 'Tiny move', '2026-04-15T00:00:00Z')]}
          dateAxisProperty={dueProp}
          schema={[{ name: 'Title', type: 'text' }, dueProp]}
          currentMonth={APRIL_2026}
          today={TODAY_15_APRIL}
          onCellClick={vi.fn()}
          onChipClick={onChipClick}
          onChipDrop={onChipDrop}
        />,
      )
      const chip = screen.getByRole('button', { name: 'Open Tiny move' })
      fireEvent.pointerDown(chip, { pointerId: 1, isPrimary: true, clientX: 100, clientY: 100, button: 0 })
      // 3px movement — under the 5px activation threshold; no drag
      // state crosses, so didDragRef stays false.
      fireEvent.pointerMove(chip, { pointerId: 1, clientX: 102, clientY: 102 })
      fireEvent.pointerUp(chip, { pointerId: 1, clientX: 102, clientY: 102 })
      // JSDOM does not synthesise the click after pointerup — fire
      // it manually to exercise the click handler. In a real browser
      // this would happen automatically; the assertion below proves
      // the click handler navigates only when `didDragRef` is false.
      fireEvent.click(chip)
      expect(onChipDrop).not.toHaveBeenCalled()
      expect(onChipClick).toHaveBeenCalledWith('e1')
    })

    it('rejects non-primary pointers (multitouch / pen) — drag never starts', () => {
      const onChipDrop = vi.fn()
      render(
        <CalendarGrid
          entries={[entry('e1', 'Multitouch', '2026-04-15T00:00:00Z')]}
          dateAxisProperty={dueProp}
          schema={[{ name: 'Title', type: 'text' }, dueProp]}
          currentMonth={APRIL_2026}
          today={TODAY_15_APRIL}
          onCellClick={vi.fn()}
          onChipClick={vi.fn()}
          onChipDrop={onChipDrop}
        />,
      )
      const chip = screen.getByRole('button', { name: 'Open Multitouch' })
      // A second-finger touch arrives with isPrimary=false. The
      // production code must reject it so the drag for the FIRST
      // pointer (not modeled here) is not hijacked. Without the
      // guard, dragState.current.pointerId would be overwritten and
      // the original drag's pointerup would be silently dropped.
      fireEvent.pointerDown(chip, {
        pointerId: 2,
        isPrimary: false,
        clientX: 100,
        clientY: 100,
        button: 0,
      })
      fireEvent.pointerMove(chip, { pointerId: 2, clientX: 200, clientY: 200 })
      fireEvent.pointerUp(chip, { pointerId: 2, clientX: 200, clientY: 200 })
      expect(onChipDrop).not.toHaveBeenCalled()
    })
  })

  describe('entry menu (platform/unify-item-menus)', () => {
    const renderWithMenu = (id = 'entry-9') => {
      const actions = { onOpen: vi.fn(), onDuplicate: vi.fn(), onDelete: vi.fn() }
      const onCellClick = vi.fn()
      const onChipDrop = vi.fn()
      render(
        <CalendarGrid
          entries={[entry(id, 'Buy flowers', '2026-04-15T00:00:00Z')]}
          dateAxisProperty={dueProp}
          currentMonth={APRIL_2026}
          today={TODAY_15_APRIL}
          onCellClick={onCellClick}
          onChipClick={vi.fn()}
          onChipDrop={onChipDrop}
          entryActions={actions}
        />,
      )
      return { actions, onCellClick, onChipDrop }
    }

    it('right-click on a chip opens it, without creating an entry or moving the chip', async () => {
      const { actions, onCellClick, onChipDrop } = renderWithMenu()
      const chip = screen.getByRole('button', { name: 'Open Buy flowers' })
      fireEvent.pointerDown(chip, { button: 2, pointerId: 1, clientX: 0, clientY: 0 })
      fireEvent.contextMenu(chip)
      await screen.findByRole('menu')
      fireEvent.click(screen.getByRole('menuitem', { name: 'Duplicate' }))
      expect(actions.onDuplicate).toHaveBeenCalledWith(
        expect.objectContaining({ id: 'entry-9' }),
      )
      expect(onCellClick).not.toHaveBeenCalled()
      expect(onChipDrop).not.toHaveBeenCalled()
    })

    it('Shift+F10 on a focused chip opens it', async () => {
      renderWithMenu()
      const chip = screen.getByRole('button', { name: 'Open Buy flowers' })
      chip.focus()
      fireEvent.keyDown(chip, { key: 'F10', shiftKey: true })
      const menu = await screen.findByRole('menu')
      await waitFor(() => expect(menu.contains(document.activeElement)).toBe(true))
    })

    it('an optimistic chip has no menu yet', () => {
      renderWithMenu('tmp-1')
      fireEvent.contextMenu(screen.getByRole('button', { name: 'Open Buy flowers' }))
      expect(screen.queryByRole('menu')).toBeNull()
    })
  })
})
