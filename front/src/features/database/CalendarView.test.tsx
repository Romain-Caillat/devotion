import { act, render, screen, waitFor, fireEvent, within } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import axe from 'axe-core'
import { MemoryRouter } from 'react-router'
import { Toaster } from 'sonner'
import { CalendarView } from './CalendarView'
import type { Block } from '@/lib/types'
import { stubViewport } from '@/test-fixtures'

const { ApiError } = vi.hoisted(() => {
  class ApiError extends Error {
    readonly code: string
    constructor(message: string, code = 'UNKNOWN_ERROR') {
      super(message)
      this.name = 'ApiError'
      this.code = code
    }
  }
  return { ApiError }
})

vi.mock('@/lib/api', () => ({
  ApiError,
  addProperty: vi.fn(),
  createEntry: vi.fn(),
  updateEntryValues: vi.fn(),
  // The api module re-exports updateEntryValues from a separate file in
  // the real build; the mock above stands in for both the named import
  // we use directly in CalendarView and any indirect re-imports the
  // helper layer might add later.
  listFilteredCollectionEntries: vi.fn(async () => []),
  updateViewConfig: vi.fn(),
}))

vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: vi.fn(),
}))

const navigateMock = vi.fn()
vi.mock('react-router', async () => {
  const actual = await vi.importActual<typeof import('react-router')>('react-router')
  return {
    ...actual,
    useNavigate: () => navigateMock,
  }
})

import {
  createEntry,
  listFilteredCollectionEntries,
  updateEntryValues,
  updateViewConfig,
} from '@/lib/api'

function makeCollection(
  schemaOverride?: Array<{ name: string; type: string }>,
): Block {
  return {
    id: 'collection-uuid-1',
    type: 'collection',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: {
      title: 'Tasks',
      schema:
        schemaOverride ?? [
          { name: 'Title', type: 'text' },
          { name: 'Due', type: 'date' },
        ],
    },
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-13T00:00:00Z',
    updatedAt: '2026-04-13T00:00:00Z',
  }
}

function makeView(properties: Record<string, unknown> = {}): Block {
  return {
    id: 'view-uuid-1',
    type: 'collection-view',
    parentId: 'collection-uuid-1',
    sortOrder: 0,
    version: 1,
    properties: { viewType: 'calendar', ...properties },
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-13T00:00:00Z',
    updatedAt: '2026-04-13T00:00:00Z',
  }
}

function makeEntry(
  id: string,
  title: string,
  values: Record<string, unknown>,
): Block {
  return {
    id,
    type: 'page',
    parentId: 'collection-uuid-1',
    sortOrder: 0,
    version: 1,
    properties: { title, values },
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-13T00:00:00Z',
    updatedAt: '2026-04-13T00:00:00Z',
  }
}

function withRouter(ui: React.ReactElement) {
  return (
    <MemoryRouter>
      <main>{ui}</main>
      <Toaster />
    </MemoryRouter>
  )
}

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true })
  vi.setSystemTime(new Date('2026-04-15T12:00:00Z'))
  vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
  vi.mocked(updateViewConfig).mockResolvedValue(makeView())
  vi.mocked(createEntry).mockReset()
  vi.mocked(updateEntryValues).mockReset()
  navigateMock.mockReset()
})

// Snapshot the original `elementFromPoint` once at module load so
// per-test stubs can be reverted cleanly even when an assertion
// throws between the stub and the explicit restore line. JSDOM
// returns `undefined` for this property — the assignment back to
// `undefined` mirrors the original state.
const ORIGINAL_ELEMENT_FROM_POINT = document.elementFromPoint

afterEach(() => {
  vi.useRealTimers()
  // Defensive restore — if a test stubbed `elementFromPoint` and
  // bailed mid-flight (e.g., expectation throw), revert here so the
  // next test starts clean. No-op when the test left it untouched.
  document.elementFromPoint = ORIGINAL_ELEMENT_FROM_POINT
})

describe('CalendarView', () => {
  it('renders a 6×7 grid with role=grid', async () => {
    render(
      withRouter(
        <CalendarView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    const grid = await screen.findByRole('grid', { name: /Calendar for/ })
    expect(grid).toBeInTheDocument()
    // 42 gridcells (6 weeks × 7 days)
    const cells = await screen.findAllByRole('gridcell')
    expect(cells).toHaveLength(42)
  })

  it('marks today with aria-current="date"', async () => {
    render(
      withRouter(
        <CalendarView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    await waitFor(() => {
      const cells = screen.getAllByRole('gridcell')
      const todayCell = cells.find(
        (c) => c.getAttribute('aria-current') === 'date',
      )
      expect(todayCell).toBeDefined()
      expect(todayCell?.textContent).toContain('15')
    })
  })

  it('renders entry chips on their day cell', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Ship release', { Due: '2026-04-15T00:00:00Z' }),
      makeEntry('e2', 'Pay rent', { Due: '2026-04-20T00:00:00Z' }),
    ])
    render(
      withRouter(
        <CalendarView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    await waitFor(() => {
      expect(screen.getByText('Ship release')).toBeInTheDocument()
      expect(screen.getByText('Pay rent')).toBeInTheDocument()
    })
  })

  it('shows empty state when the schema has no Date property', async () => {
    const col = makeCollection([{ name: 'Title', type: 'text' }])
    render(
      withRouter(
        <CalendarView collection={col} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />,
      ),
    )
    await waitFor(() => {
      expect(
        screen.getByText(/Calendar needs a Date column/i),
      ).toBeInTheDocument()
    })
  })

  it('shows the date-property picker when multiple Date columns exist and groupBy is unset', async () => {
    const col = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Due', type: 'date' },
      { name: 'Reminder', type: 'date' },
    ])
    render(
      withRouter(
        <CalendarView collection={col} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />,
      ),
    )
    await waitFor(() => {
      expect(
        screen.getByLabelText('Choose a date property'),
      ).toBeInTheDocument()
    })
  })

  it('clicking an empty date creates an entry with the date pre-filled', async () => {
    vi.mocked(createEntry).mockResolvedValue(
      makeEntry('new-entry-1', 'Untitled', {
        Due: '2026-04-22T00:00:00Z',
      }),
    )
    render(
      withRouter(
        <CalendarView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    // Find the cell whose aria-label mentions April 22 and is empty.
    const cells = await screen.findAllByRole('gridcell')
    const targetCell = cells.find(
      (c) =>
        /22 April 2026/i.test(c.getAttribute('aria-label') ?? '') &&
        /no entries/i.test(c.getAttribute('aria-label') ?? ''),
    )
    expect(targetCell).toBeDefined()
    fireEvent.click(targetCell!)

    await waitFor(() =>
      expect(createEntry).toHaveBeenCalledWith('collection-uuid-1', {
        values: { Due: '2026-04-22T00:00:00Z' },
      }, expect.any(String)),
    )
    await waitFor(() =>
      expect(navigateMock).toHaveBeenCalledWith('/page/new-entry-1'),
    )
  })

  it('clicking an entry chip navigates to /page/:id', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('entry-42', 'Buy flowers', {
        Due: '2026-04-15T00:00:00Z',
      }),
    ])
    render(
      withRouter(
        <CalendarView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    const chip = await screen.findByRole('button', { name: 'Open Buy flowers' })
    fireEvent.click(chip)
    expect(navigateMock).toHaveBeenCalledWith('/page/entry-42')
  })

  it('Today button resets to the current month', async () => {
    render(
      withRouter(
        <CalendarView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    await screen.findByRole('grid')
    // Advance two months forward.
    fireEvent.click(screen.getByLabelText('Next month'))
    fireEvent.click(screen.getByLabelText('Next month'))
    expect(screen.getByRole('grid')).toHaveAttribute(
      'aria-label',
      expect.stringMatching(/June 2026/i),
    )
    fireEvent.click(screen.getByRole('button', { name: 'Today' }))
    expect(screen.getByRole('grid')).toHaveAttribute(
      'aria-label',
      expect.stringMatching(/April 2026/i),
    )
  })

  it('passes axe-core with no entries', async () => {
    const { container } = render(
      withRouter(
        <CalendarView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    await screen.findByRole('grid')
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })

  // Notion-style: drag a chip onto a different cell → optimistic
  // update + PATCH the date axis property + rollback on failure.
  describe('drag-and-drop reschedule', () => {
    it.each([
      ['the new date', '2026-04-15T00:00:00Z', '2026-04-22T00:00:00Z'],
      ['the new date at the same time', '2026-04-15T07:25:00Z', '2026-04-22T07:25:00Z'],
    ])('drops a chip on a different cell and PATCHes %s', async (_, from, to) => {
      const original = makeEntry('e1', 'Movable', { Due: from })
      const updated = makeEntry('e1', 'Movable', { Due: to })
      vi.mocked(listFilteredCollectionEntries).mockResolvedValue([original])
      vi.mocked(updateEntryValues).mockResolvedValue(updated)
      render(
        withRouter(
          <CalendarView
            collection={makeCollection()}
            viewBlock={makeView()}
            onCollectionUpdated={vi.fn()}
          />,
        ),
      )
      const chip = await screen.findByRole('button', { name: 'Open Movable' })
      const targetCell = document.querySelector(
        '[data-day-key="2026-04-22"]',
      ) as HTMLElement
      expect(targetCell).toBeTruthy()
      // Restored by the module-level `afterEach`.
      document.elementFromPoint = vi.fn().mockReturnValue(targetCell) as unknown as typeof document.elementFromPoint

      fireEvent.pointerDown(chip, { pointerId: 1, isPrimary: true, clientX: 100, clientY: 100, button: 0 })
      fireEvent.pointerMove(chip, { pointerId: 1, clientX: 200, clientY: 200 })
      fireEvent.pointerUp(chip, { pointerId: 1, clientX: 200, clientY: 200 })

      await waitFor(() => {
        expect(updateEntryValues).toHaveBeenCalledWith('e1', {
          Due: to,
        })
      })
      // No navigate (drag, not click).
      expect(navigateMock).not.toHaveBeenCalled()
      // Restoration handled by module-level afterEach
    })

    it('drops a chip back on the SAME cell — no PATCH (no-op gate)', async () => {
      const original = makeEntry('e1', 'Stays', { Due: '2026-04-15T00:00:00Z' })
      vi.mocked(listFilteredCollectionEntries).mockResolvedValue([original])
      render(
        withRouter(
          <CalendarView
            collection={makeCollection()}
            viewBlock={makeView()}
            onCollectionUpdated={vi.fn()}
          />,
        ),
      )
      const chip = await screen.findByRole('button', { name: 'Open Stays' })
      const sameCell = document.querySelector(
        '[data-day-key="2026-04-15"]',
      ) as HTMLElement
      // Restored by the module-level `afterEach`.
      document.elementFromPoint = vi.fn().mockReturnValue(sameCell) as unknown as typeof document.elementFromPoint

      fireEvent.pointerDown(chip, { pointerId: 1, isPrimary: true, clientX: 100, clientY: 100, button: 0 })
      fireEvent.pointerMove(chip, { pointerId: 1, clientX: 110, clientY: 110 })
      fireEvent.pointerUp(chip, { pointerId: 1, clientX: 110, clientY: 110 })

      // Give any pending microtasks time to settle.
      await Promise.resolve()
      expect(updateEntryValues).not.toHaveBeenCalled()
      // Restoration handled by module-level afterEach
    })

    it('rollback restores the pre-drag state when PATCH fails (with optimistic intermediate)', async () => {
      const original = makeEntry('e1', 'Will revert', {
        Due: '2026-04-15T00:00:00Z',
      })
      vi.mocked(listFilteredCollectionEntries).mockResolvedValue([original])
      // Hold the rejection until the test triggers it, so we can
      // verify the optimistic intermediate state — the chip on April
      // 22 — between pointerUp and the rollback. With
      // `mockRejectedValue` the promise is already rejected when the
      // production code calls it, and the rollback can land before
      // the intermediate assertion runs.
      let rejectPatch: ((err: Error) => void) | null = null
      vi.mocked(updateEntryValues).mockImplementation(
        () =>
          new Promise((_, reject) => {
            rejectPatch = reject
          }),
      )
      render(
        withRouter(
          <CalendarView
            collection={makeCollection()}
            viewBlock={makeView()}
            onCollectionUpdated={vi.fn()}
          />,
        ),
      )
      const chip = await screen.findByRole('button', { name: 'Open Will revert' })
      const targetCell = document.querySelector(
        '[data-day-key="2026-04-22"]',
      ) as HTMLElement
      // Restored by the module-level `afterEach`.
      document.elementFromPoint = vi.fn().mockReturnValue(targetCell) as unknown as typeof document.elementFromPoint

      fireEvent.pointerDown(chip, { pointerId: 1, isPrimary: true, clientX: 100, clientY: 100, button: 0 })
      fireEvent.pointerMove(chip, { pointerId: 1, clientX: 200, clientY: 200 })
      fireEvent.pointerUp(chip, { pointerId: 1, clientX: 200, clientY: 200 })

      // Wait for the optimistic state to commit AND the PATCH call
      // to be issued. This proves the optimistic intermediate state
      // existed — without this assertion, a regression that silently
      // never applies the optimistic update would still pass the
      // post-rollback assertion below.
      await waitFor(() => {
        const aprilTwentyTwoIntermediate = document.querySelector(
          '[data-day-key="2026-04-22"]',
        ) as HTMLElement
        expect(aprilTwentyTwoIntermediate.textContent ?? '').toMatch(
          /Will revert/,
        )
      })
      expect(updateEntryValues).toHaveBeenCalled()

      // Trigger the rejection AFTER the optimistic intermediate has
      // been verified — this is the cleanest way to assert both the
      // forward optimistic state and the rollback in a single test.
      rejectPatch!(new Error('Server down'))

      // After the rejection settles, the chip is back on its original
      // cell (April 15) and absent from April 22.
      await waitFor(() => {
        const aprilFifteen = document.querySelector(
          '[data-day-key="2026-04-15"]',
        ) as HTMLElement
        expect(aprilFifteen.textContent).toMatch(/Will revert/)
      })
      const aprilTwentyTwo = document.querySelector(
        '[data-day-key="2026-04-22"]',
      ) as HTMLElement
      expect(aprilTwentyTwo.textContent ?? '').not.toMatch(/Will revert/)
      // Restoration handled by module-level afterEach
    })
  })
})

// platform/adapt-mobile-layout — the calendar on a phone is an agenda.
describe('CalendarView on a phone', () => {
  let restore: () => void
  beforeEach(() => {
    restore = stubViewport(true)
  })
  afterEach(() => restore())

  it('lists the month entries by day instead of the month grid', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('late', 'Dentist', { Due: '2026-04-28T00:00:00Z' }),
      makeEntry('early', 'Pay rent', { Due: '2026-04-02T00:00:00Z' }),
      makeEntry('next-month', 'Holidays', { Due: '2026-05-03T00:00:00Z' }),
      makeEntry('undated', 'Someday', {}),
    ])
    render(
      withRouter(
        <CalendarView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    const early = await screen.findByRole('button', { name: /Pay rent/ })
    expect(screen.queryByRole('grid')).not.toBeInTheDocument()
    // Date order, one heading per day, other months left out.
    const late = screen.getByRole('button', { name: /Dentist/ })
    expect(early.compareDocumentPosition(late) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    expect(screen.getByRole('region', { name: /2 April/i })).toBeInTheDocument()
    expect(screen.queryByText('Holidays')).not.toBeInTheDocument()
    expect(screen.queryByText('Someday')).not.toBeInTheDocument()

    fireEvent.click(late)
    expect(navigateMock).toHaveBeenCalledWith('/page/late')
  })

  it('lets the month header wrap, with the navigation grouped at the right', async () => {
    render(
      withRouter(
        <CalendarView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    const nav = await screen.findByTestId('calendar-month-nav')
    expect(nav.parentElement).toHaveClass('flex-wrap')
    expect(nav).toHaveClass('ml-auto', 'shrink-0')
    expect(nav).toContainElement(screen.getByRole('button', { name: 'Previous month' }))
    expect(nav).toContainElement(screen.getByRole('button', { name: 'Next month' }))
  })

  it('creates an entry on today from the agenda', async () => {
    vi.mocked(createEntry).mockResolvedValue(
      makeEntry('new-entry-1', '', { Due: '2026-04-15T00:00:00Z' }),
    )
    render(
      withRouter(
        <CalendarView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    expect(await screen.findByText('No entries this month')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'New entry on 15 April' }))
    await waitFor(() =>
      expect(createEntry).toHaveBeenCalledWith('collection-uuid-1', {
        values: { Due: '2026-04-15T00:00:00Z' },
      }, expect.any(String)),
    )
    await waitFor(() => expect(navigateMock).toHaveBeenCalledWith('/page/new-entry-1'))
  })

  it('offers no create button on a read-only surface', async () => {
    render(
      withRouter(
        <CalendarView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
          readOnly
        />,
      ),
    )
    expect(await screen.findByText('No entries this month')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /New entry/ })).not.toBeInTheDocument()
  })

  it('moves an entry to another day from the menu a long press on its row opens', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('late', 'Dentist', { Due: '2026-04-28T00:00:00Z' }),
    ])
    vi.mocked(updateEntryValues).mockResolvedValue(
      makeEntry('late', 'Dentist', { Due: '2026-04-30T00:00:00Z' }),
    )
    render(
      withRouter(
        <CalendarView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    const row = await screen.findByRole('button', { name: /Dentist/ })
    fireEvent.touchStart(row, { touches: [{ clientX: 5, clientY: 5 }] })
    act(() => {
      vi.advanceTimersByTime(600)
    })
    fireEvent.touchEnd(row)
    // The hold opens the shared entry menu, not the page.
    await screen.findByRole('menu')
    expect(screen.getAllByRole('menuitem').map((i) => i.textContent)).toEqual([
      'Open',
      'Duplicate',
      'Move to another day',
      'Delete',
    ])
    expect(navigateMock).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole('menuitem', { name: 'Move to another day' }))

    const sheet = await screen.findByRole('dialog', { name: 'Move Dentist' })
    expect(within(sheet).getByLabelText('New day')).toHaveValue('2026-04-28')
    fireEvent.change(within(sheet).getByLabelText('New day'), { target: { value: '2026-04-30' } })
    fireEvent.click(within(sheet).getByRole('button', { name: 'Move' }))
    await waitFor(() =>
      expect(updateEntryValues).toHaveBeenCalledWith('late', { Due: '2026-04-30T00:00:00Z' }),
    )
  })

  it('opens on a short tap and never offers a move on a read-only surface', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('late', 'Dentist', { Due: '2026-04-28T00:00:00Z' }),
    ])
    render(
      withRouter(
        <CalendarView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
          readOnly
        />,
      ),
    )
    const row = await screen.findByRole('button', { name: /Dentist/ })
    fireEvent.contextMenu(row)
    await screen.findByRole('menu')
    expect(screen.getAllByRole('menuitem').map((i) => i.textContent)).toEqual(['Open'])
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    fireEvent.keyDown(screen.getByRole('menu'), { key: 'Escape' })
    await waitFor(() => expect(screen.queryByRole('menu')).not.toBeInTheDocument())
    fireEvent.click(row)
    expect(navigateMock).toHaveBeenCalledWith('/page/late')
    expect(updateEntryValues).not.toHaveBeenCalled()
  })
})
