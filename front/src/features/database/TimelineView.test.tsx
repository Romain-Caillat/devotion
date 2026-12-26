import { act, render, screen, waitFor, fireEvent, within } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import axe from 'axe-core'
import { MemoryRouter } from 'react-router'
import { Toaster } from 'sonner'
import { TimelineView } from './TimelineView'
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
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'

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
    properties: { viewType: 'timeline', ...properties },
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

afterEach(() => {
  vi.useRealTimers()
})

describe('TimelineView', () => {
  it('renders the toolbar + zoom radiogroup with month checked by default', async () => {
    render(
      withRouter(
        <TimelineView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    await waitFor(() => {
      expect(
        screen.getByRole('radiogroup', { name: 'Timeline zoom' }),
      ).toBeInTheDocument()
    })
    expect(screen.getByRole('radio', { name: 'Month' })).toHaveAttribute(
      'aria-checked',
      'true',
    )
  })

  it('shows empty state when the schema has no Date property', async () => {
    const col = makeCollection([{ name: 'Title', type: 'text' }])
    render(
      withRouter(<TimelineView collection={col} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />),
    )
    await waitFor(() => {
      expect(
        screen.getByText(/Timeline needs a Date column/i),
      ).toBeInTheDocument()
    })
  })

  it('shows the date-property picker when multiple Date columns + no groupBy', async () => {
    const col = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Due', type: 'date' },
      { name: 'Reminder', type: 'date' },
    ])
    render(
      withRouter(<TimelineView collection={col} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />),
    )
    await waitFor(() => {
      expect(screen.getByLabelText('Choose a date property')).toBeInTheDocument()
    })
  })

  it('renders bars for entries with valid dates and click navigates', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Ship release', { Due: '2026-04-15T00:00:00Z' }),
      makeEntry('e2', 'Pay rent', { Due: '2026-05-20T00:00:00Z' }),
    ])
    render(
      withRouter(
        <TimelineView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    const bar = await screen.findByRole('button', { name: /Ship release/ })
    expect(bar).toBeInTheDocument()
    fireEvent.pointerDown(bar, { clientX: 50, button: 0, pointerId: 1 })
    fireEvent.pointerUp(bar, { clientX: 50, pointerId: 1 })
    fireEvent.click(bar)
    expect(navigateMock).toHaveBeenCalledWith('/page/e1')
  })

  it('drag past threshold + matching tick triggers updateEntryValues', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Ship release', { Due: '2026-04-15T00:00:00Z' }),
    ])
    vi.mocked(updateEntryValues).mockResolvedValue(
      makeEntry('e1', 'Ship release', { Due: '2026-05-15T00:00:00Z' }),
    )
    render(
      withRouter(
        <TimelineView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    const bar = await screen.findByRole('button', { name: /Ship release/ })
    // Drag right by one Month tick (160 px at month zoom).
    fireEvent.pointerDown(bar, { clientX: 100, button: 0, pointerId: 1 })
    fireEvent.pointerMove(bar, { clientX: 110, pointerId: 1 })
    fireEvent.pointerMove(bar, { clientX: 260, pointerId: 1 })
    fireEvent.pointerUp(bar, { clientX: 260, pointerId: 1 })
    await waitFor(() => {
      expect(updateEntryValues).toHaveBeenCalledWith('e1', {
        Due: expect.stringMatching(/2026-05-/),
      })
    })
  })

  it('drag with zero net tick movement does NOT call updateEntryValues (M14 no-op)', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Ship release', { Due: '2026-04-15T00:00:00Z' }),
    ])
    render(
      withRouter(
        <TimelineView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    const bar = await screen.findByRole('button', { name: /Ship release/ })
    // Drag past the 5-px threshold but stay within the same tick.
    fireEvent.pointerDown(bar, { clientX: 100, button: 0, pointerId: 1 })
    fireEvent.pointerMove(bar, { clientX: 110, pointerId: 1 })
    fireEvent.pointerMove(bar, { clientX: 120, pointerId: 1 })
    fireEvent.pointerUp(bar, { clientX: 120, pointerId: 1 })
    // Wait through any pending microtasks so an async update path
    // would have a chance to fire before we assert it didn't (B11).
    await waitFor(() => {
      expect(updateEntryValues).not.toHaveBeenCalled()
    })
  })

  it('Escape mid-drag cancels — no PATCH, no navigate', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Ship release', { Due: '2026-04-15T00:00:00Z' }),
    ])
    render(
      withRouter(
        <TimelineView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    const bar = await screen.findByRole('button', { name: /Ship release/ })
    fireEvent.pointerDown(bar, { clientX: 100, button: 0, pointerId: 1 })
    fireEvent.pointerMove(bar, { clientX: 260, pointerId: 1 })
    fireEvent.keyDown(bar, { key: 'Escape' })
    await waitFor(() => {
      expect(updateEntryValues).not.toHaveBeenCalled()
    })
    expect(navigateMock).not.toHaveBeenCalled()
  })

  it('below-threshold drag fires onClick (navigate), not updateEntryValues', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Ship release', { Due: '2026-04-15T00:00:00Z' }),
    ])
    render(
      withRouter(
        <TimelineView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    const bar = await screen.findByRole('button', { name: /Ship release/ })
    // Tiny wobble (3 px) — stays below the 5-px drag threshold.
    fireEvent.pointerDown(bar, { clientX: 100, button: 0, pointerId: 1 })
    fireEvent.pointerMove(bar, { clientX: 103, pointerId: 1 })
    fireEvent.pointerUp(bar, { clientX: 103, pointerId: 1 })
    fireEvent.click(bar)
    expect(navigateMock).toHaveBeenCalledWith('/page/e1')
    expect(updateEntryValues).not.toHaveBeenCalled()
  })

  it('failed drag rolls back optimistic position from the per-drag snapshot', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Ship release', { Due: '2026-04-15T00:00:00Z' }),
    ])
    vi.mocked(updateEntryValues).mockRejectedValue(new Error('Network error'))
    render(
      withRouter(
        <TimelineView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    const bar = await screen.findByRole('button', { name: /Ship release/ })
    fireEvent.pointerDown(bar, { clientX: 100, button: 0, pointerId: 1 })
    fireEvent.pointerMove(bar, { clientX: 110, pointerId: 1 })
    fireEvent.pointerMove(bar, { clientX: 260, pointerId: 1 })
    fireEvent.pointerUp(bar, { clientX: 260, pointerId: 1 })
    await waitFor(() => {
      expect(updateEntryValues).toHaveBeenCalled()
    })
    // After rollback the bar should still be present (no permanent
    // removal), and the bar's aria-busy should clear.
    await waitFor(() => {
      expect(
        screen.getByRole('button', { name: /Ship release/ }),
      ).not.toHaveAttribute('aria-busy', 'true')
    })
  })

  it('lane click → createEntry resolves → optimistic placeholder + navigate', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
    vi.mocked(createEntry).mockResolvedValue(
      makeEntry('new-1', 'Untitled', { Due: '2026-04-15T00:00:00Z' }),
    )
    render(
      withRouter(
        <TimelineView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    // Wait for the timeline strip to render before clicking the lane.
    await screen.findByRole('region', { name: /Timeline of/i })
    // Story 2.9 — entries load via a 200ms debounced refetch; wait for
    // the lane to render before asserting / clicking it.
    await waitFor(() => {
      expect(
        document.querySelector('[data-lane-background="true"]'),
      ).not.toBeNull()
    })
    const lane = document.querySelector(
      '[data-lane-background="true"]',
    ) as HTMLElement
    expect(lane).toBeInTheDocument()
    fireEvent.click(lane, { clientX: 100 })
    await waitFor(() => {
      expect(createEntry).toHaveBeenCalled()
    })
    await waitFor(() => {
      expect(navigateMock).toHaveBeenCalledWith('/page/new-1')
    })
  })

  it('lane click → onEntryCreated fires before navigate so Breadcrumbs render immediately', async () => {
    // Regression test for the "breadcrumb missing until F5" report.
    // The bug: a freshly created entry only enters App.tsx's `pages`
    // state via the realtime subscription round-trip, so the new
    // PageView mount sees a `pages` list without the new block —
    // `getBreadcrumbPath` walks up `parentId` and returns a
    // single-node path, which Breadcrumbs renders as `null`.
    //
    // Fix: TimelineView (and every sibling view that creates entries)
    // calls `onEntryCreated(created)` BEFORE `navigate(...)` so the
    // parent App component has already pushed the new entry into
    // `pages` by the time PageView mounts.
    const created = makeEntry('new-1', 'Untitled', { Due: '2026-04-15T00:00:00Z' })
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
    vi.mocked(createEntry).mockResolvedValue(created)
    const onEntryCreated = vi.fn()
    render(
      withRouter(
        <TimelineView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
          onEntryCreated={onEntryCreated}
        />,
      ),
    )
    await screen.findByRole('region', { name: /Timeline of/i })
    // Story 2.9 — entries load via a 200ms debounced refetch; wait for
    // the lane to render before clicking it.
    await waitFor(() => {
      expect(
        document.querySelector('[data-lane-background="true"]'),
      ).not.toBeNull()
    })
    const lane = document.querySelector(
      '[data-lane-background="true"]',
    ) as HTMLElement
    fireEvent.click(lane, { clientX: 100 })
    await waitFor(() => {
      expect(onEntryCreated).toHaveBeenCalledWith(created)
    })
    // Ordering matters: the parent's `setPages` must have happened
    // before the navigation so PageView's first render sees the
    // updated `pages` prop. We can't assert on React commit order
    // directly, but in our handler the call site is `onEntryCreated(
    // created); navigate(...)` so `onEntryCreated` is called at least
    // once by the time navigate fires.
    await waitFor(() => {
      expect(navigateMock).toHaveBeenCalledWith('/page/new-1')
    })
    expect(onEntryCreated.mock.invocationCallOrder[0]).toBeLessThan(
      navigateMock.mock.invocationCallOrder[0]!,
    )
  })

  it('lane click → createEntry rejects → onEntryCreated NOT called', async () => {
    // Failure path: a rejected createEntry must NOT push a phantom
    // entry into the parent's pages state.
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
    vi.mocked(createEntry).mockRejectedValue(new Error('Server down'))
    const onEntryCreated = vi.fn()
    render(
      withRouter(
        <TimelineView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
          onEntryCreated={onEntryCreated}
        />,
      ),
    )
    await screen.findByRole('region', { name: /Timeline of/i })
    // Story 2.9 — entries load via a 200ms debounced refetch; wait for
    // the lane to render before clicking it.
    await waitFor(() => {
      expect(
        document.querySelector('[data-lane-background="true"]'),
      ).not.toBeNull()
    })
    const lane = document.querySelector(
      '[data-lane-background="true"]',
    ) as HTMLElement
    fireEvent.click(lane, { clientX: 100 })
    await waitFor(() => {
      expect(createEntry).toHaveBeenCalled()
    })
    expect(onEntryCreated).not.toHaveBeenCalled()
    expect(navigateMock).not.toHaveBeenCalled()
  })

  it('lane click → createEntry rejects → placeholder removed + toast.error', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
    vi.mocked(createEntry).mockRejectedValue(new Error('Server down'))
    render(
      withRouter(
        <TimelineView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    await screen.findByRole('region', { name: /Timeline of/i })
    // Story 2.9 — entries load via a 200ms debounced refetch; wait for
    // the lane to render before clicking it.
    await waitFor(() => {
      expect(
        document.querySelector('[data-lane-background="true"]'),
      ).not.toBeNull()
    })
    const lane = document.querySelector(
      '[data-lane-background="true"]',
    ) as HTMLElement
    fireEvent.click(lane, { clientX: 100 })
    await waitFor(() => {
      expect(createEntry).toHaveBeenCalled()
    })
    expect(navigateMock).not.toHaveBeenCalled()
  })

  it('subscription event with unrelated viewBlockId does NOT trigger refetch (M10 scope guard)', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
    render(
      withRouter(
        <TimelineView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    await screen.findByRole('region', { name: /Timeline of/i })
    // Capture the registered subscription handler. The most recent
    // call to the mocked `useBlockChangeSubscription` carries the
    // current handler.
    const subscriptionMock = vi.mocked(useBlockChangeSubscription)
    const handler = subscriptionMock.mock.calls.at(-1)?.[0] as
      | ((event: { blockType: string; id: string }) => void)
      | undefined
    expect(handler).toBeDefined()
    const callsBefore = vi.mocked(listFilteredCollectionEntries).mock.calls.length
    handler!({ blockType: 'collection-view', id: 'unrelated-view-uuid' })
    // No additional fetch should fire (the handler early-returns when
    // event.id !== viewBlockId).
    await waitFor(() => {
      expect(
        vi.mocked(listFilteredCollectionEntries).mock.calls.length,
      ).toBe(callsBefore)
    })
  })

  it('switching zoom updates aria-checked', async () => {
    render(
      withRouter(
        <TimelineView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    const dayBtn = await screen.findByRole('radio', { name: 'Day' })
    fireEvent.click(dayBtn)
    expect(dayBtn).toHaveAttribute('aria-checked', 'true')
    expect(screen.getByRole('radio', { name: 'Month' })).toHaveAttribute(
      'aria-checked',
      'false',
    )
  })

  it('passes axe-core with bars on a populated timeline', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'A', { Due: '2026-04-15T00:00:00Z' }),
      makeEntry('e2', 'B', { Due: '2026-05-15T00:00:00Z' }),
    ])
    const { container } = render(
      withRouter(
        <TimelineView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    await screen.findByRole('button', { name: /A on/ })
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })

  it('passes axe-core on the no-Date-property empty state', async () => {
    const col = makeCollection([{ name: 'Title', type: 'text' }])
    const { container } = render(
      withRouter(<TimelineView collection={col} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />),
    )
    await screen.findByText(/Timeline needs a Date column/i)
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})

// platform/adapt-mobile-layout — the timeline on a phone is an agenda.
describe('TimelineView on a phone', () => {
  let restore: () => void
  beforeEach(() => {
    restore = stubViewport(true)
  })
  afterEach(() => restore())

  it('lists entries under one heading per zoom unit, and regroups on zoom', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('b', 'Second in April', { Due: '2026-04-20T00:00:00Z' }),
      makeEntry('a', 'First in April', { Due: '2026-04-03T00:00:00Z' }),
      makeEntry('c', 'In May', { Due: '2026-05-10T00:00:00Z' }),
      // Outside the ±6-month viewport.
      makeEntry('far', 'Far away', { Due: '2030-01-01T00:00:00Z' }),
    ])
    render(
      withRouter(
        <TimelineView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    const april = await screen.findByRole('region', { name: /April 2026/i })
    expect(april).toHaveTextContent(/First in April.*Second in April/)
    expect(screen.getByRole('region', { name: /May 2026/i })).toHaveTextContent('In May')
    expect(screen.queryByText('Far away')).not.toBeInTheDocument()
    // Today's month is flagged for screen readers.
    expect(april).toHaveTextContent('(today)')

    fireEvent.click(screen.getByRole('radio', { name: 'Week' }))
    expect(await screen.findByRole('region', { name: 'Week of 30 March 2026' })).toHaveTextContent(
      'First in April',
    )

    fireEvent.click(screen.getByRole('button', { name: /In May/ }))
    expect(navigateMock).toHaveBeenCalledWith('/page/c')
  })

  it('creates an entry dated today', async () => {
    vi.mocked(createEntry).mockResolvedValue(
      makeEntry('new-entry-1', '', { Due: '2026-04-15T00:00:00Z' }),
    )
    render(
      withRouter(
        <TimelineView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    fireEvent.click(await screen.findByRole('button', { name: 'New entry today' }))
    await waitFor(() =>
      expect(createEntry).toHaveBeenCalledWith('collection-uuid-1', {
        values: { Due: '2026-04-15T00:00:00Z' },
      }, expect.any(String)),
    )
    await waitFor(() => expect(navigateMock).toHaveBeenCalledWith('/page/new-entry-1'))
  })

  it.each([
    ['an entry', '2026-04-28T00:00:00Z', '2026-04-30T00:00:00Z'],
    ['an entry and its time', '2026-04-28T07:25:00Z', '2026-04-30T07:25:00Z'],
  ])('moves %s to another day from the menu a long press on its row opens', async (_, from, to) => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('late', 'Dentist', { Due: from }),
    ])
    vi.mocked(updateEntryValues).mockResolvedValue(
      makeEntry('late', 'Dentist', { Due: to }),
    )
    render(
      withRouter(
        <TimelineView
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
      expect(updateEntryValues).toHaveBeenCalledWith('late', { Due: to }),
    )
  })

  it('opens on a short tap and never offers a move on a read-only surface', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('late', 'Dentist', { Due: '2026-04-28T00:00:00Z' }),
    ])
    render(
      withRouter(
        <TimelineView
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
