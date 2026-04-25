import { render, screen, waitFor, fireEvent } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import axe from 'axe-core'
import { MemoryRouter } from 'react-router'
import { Toaster } from 'sonner'
import { CalendarView } from './CalendarView'
import type { Block } from '@/lib/types'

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
  getDefaultCollectionView: vi.fn(),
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
  getDefaultCollectionView,
  listFilteredCollectionEntries,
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
    encryptionTier: 4,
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
    encryptionTier: 4,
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
    encryptionTier: 4,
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
  vi.mocked(getDefaultCollectionView).mockResolvedValue(makeView())
  vi.mocked(updateViewConfig).mockResolvedValue(makeView())
  vi.mocked(createEntry).mockReset()
  navigateMock.mockReset()
})

afterEach(() => {
  vi.useRealTimers()
})

describe('CalendarView', () => {
  it('renders a 6×7 grid with role=grid', async () => {
    render(
      withRouter(
        <CalendarView
          collection={makeCollection()}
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
        <CalendarView collection={col} onCollectionUpdated={vi.fn()} />,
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
    vi.mocked(getDefaultCollectionView).mockResolvedValue(
      makeView({ groupBy: undefined }),
    )
    render(
      withRouter(
        <CalendarView collection={col} onCollectionUpdated={vi.fn()} />,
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
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    // Find the cell whose aria-label mentions April 22 and is empty.
    const cells = await screen.findAllByRole('gridcell')
    const targetCell = cells.find(
      (c) =>
        /22 avril 2026/i.test(c.getAttribute('aria-label') ?? '') &&
        /no entries/i.test(c.getAttribute('aria-label') ?? ''),
    )
    expect(targetCell).toBeDefined()
    fireEvent.click(targetCell!)

    await waitFor(() =>
      expect(createEntry).toHaveBeenCalledWith('collection-uuid-1', {
        values: { Due: '2026-04-22T00:00:00Z' },
      }),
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
      expect.stringMatching(/juin 2026/i),
    )
    fireEvent.click(screen.getByRole('button', { name: 'Today' }))
    expect(screen.getByRole('grid')).toHaveAttribute(
      'aria-label',
      expect.stringMatching(/avril 2026/i),
    )
  })

  it('passes axe-core with no entries', async () => {
    const { container } = render(
      withRouter(
        <CalendarView
          collection={makeCollection()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    await screen.findByRole('grid')
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})
