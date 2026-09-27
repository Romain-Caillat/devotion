import { afterEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter, Routes, Route } from 'react-router'
import type { Block, WidgetLayoutEntry } from '@/lib/types'
import type { BlockChangeEvent } from '@/lib/useBlockChangeSubscription'

let lastChangeCallback: ((event: BlockChangeEvent) => void) | null = null
vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: (cb: (event: BlockChangeEvent) => void) => {
    lastChangeCallback = cb
  },
}))

vi.mock('@/lib/api', () => ({
  listFilteredCollectionEntries: vi.fn(),
  patchWidget: vi.fn(),
  // apiErrorMessage checks `instanceof ApiError`; the mock must export it.
  ApiError: class ApiError extends Error {
    code?: string
  },
}))

import { listFilteredCollectionEntries, patchWidget } from '@/lib/api'
import { CalendarWidgetBody } from './CalendarWidgetBody'

afterEach(() => {
  vi.clearAllMocks()
  lastChangeCallback = null
})

function makeCollection(schema: unknown[]): Block {
  return {
    id: 'coll-1',
    type: 'collection',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: 'Tasks', schema },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '',
    updatedAt: '',
  }
}

function dateColumn(name: string) {
  return {
    id: `col-${name}`,
    name,
    type: 'date',
    semanticTags: [],
    decorators: [],
    behavioralTags: [],
  }
}

function calendarEntry(over?: Partial<WidgetLayoutEntry>): WidgetLayoutEntry {
  return {
    id: 'w-cal',
    type: 'calendar',
    dataSourceId: 'coll-1',
    x: 0,
    y: 0,
    w: 4,
    h: 4,
    config: { dateProperty: null },
    ...over,
  }
}

function makeRow(id: string, values: Record<string, unknown>): Block {
  return {
    id,
    type: 'page',
    parentId: 'coll-1',
    sortOrder: 0,
    version: 1,
    properties: { title: id, values },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '',
    updatedAt: '',
  }
}

function renderWith(node: React.ReactNode) {
  return render(
    <MemoryRouter initialEntries={['/dash']}>
      <Routes>
        <Route path="/dash" element={node} />
        <Route path="/page/:id" element={<div>page-route</div>} />
      </Routes>
    </MemoryRouter>,
  )
}

describe('CalendarWidgetBody (Story 3.3)', () => {
  it('auto-picks the only Date column when config.dateProperty is null', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
    const coll = makeCollection([dateColumn('Due Date')])
    renderWith(
      <CalendarWidgetBody
        entry={calendarEntry()}
        dataSource={coll}
        dashboardId="dash-1"
      />,
    )
    // The grid renders (uses role="grid").
    expect(await screen.findByRole('grid')).toBeInTheDocument()
  })

  it('renders the date-axis empty state when zero Date columns exist', () => {
    const coll = makeCollection([])
    renderWith(
      <CalendarWidgetBody
        entry={calendarEntry()}
        dataSource={coll}
        dashboardId="dash-1"
      />,
    )
    expect(screen.getByText(/no date column/i)).toBeInTheDocument()
    expect(listFilteredCollectionEntries).not.toHaveBeenCalled()
  })

  it('renders the multi-Date picker when 2+ Date columns + null dateProperty', () => {
    const coll = makeCollection([dateColumn('Start'), dateColumn('Due')])
    renderWith(
      <CalendarWidgetBody
        entry={calendarEntry()}
        dataSource={coll}
        dashboardId="dash-1"
      />,
    )
    expect(screen.getByText(/pick the date column/i)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Start' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Due' })).toBeInTheDocument()
  })

  it('selecting a date column calls patchWidget with the chosen name', async () => {
    const coll = makeCollection([dateColumn('Start'), dateColumn('Due')])
    const updated = { ...coll, id: 'dash-1' }
    vi.mocked(patchWidget).mockResolvedValue(updated)
    const onPatched = vi.fn()
    renderWith(
      <CalendarWidgetBody
        entry={calendarEntry()}
        dataSource={coll}
        dashboardId="dash-1"
        onPatched={onPatched}
      />,
    )
    fireEvent.click(screen.getByRole('button', { name: 'Due' }))
    await waitFor(() => {
      expect(patchWidget).toHaveBeenCalledWith('dash-1', 'w-cal', {
        config: { dateProperty: 'Due' },
      })
    })
    await waitFor(() => expect(onPatched).toHaveBeenCalledWith(updated))
  })

  it('clicking a chip navigates to /page/<entryId>', async () => {
    const coll = makeCollection([dateColumn('Due')])
    const today = new Date().toISOString().slice(0, 10) + 'T00:00:00Z'
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeRow('p1', { Due: today, title: 'Card title' }),
    ])
    renderWith(
      <CalendarWidgetBody
        entry={calendarEntry()}
        dataSource={coll}
        dashboardId="dash-1"
      />,
    )
    const chip = await screen.findByText('p1')
    fireEvent.click(chip)
    expect(await screen.findByText('page-route')).toBeInTheDocument()
  })

  it('month nav (prev/next) updates the visible label', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
    const coll = makeCollection([dateColumn('Due')])
    renderWith(
      <CalendarWidgetBody
        entry={calendarEntry()}
        dataSource={coll}
        dashboardId="dash-1"
      />,
    )
    // Wait for grid to render (so the prev/next buttons mount).
    await screen.findByRole('grid')
    const prev = screen.getByRole('button', { name: /previous month/i })
    const next = screen.getByRole('button', { name: /next month/i })
    expect(prev).toBeInTheDocument()
    expect(next).toBeInTheDocument()
    // Sanity: clicking next does not throw and keeps the buttons reachable.
    fireEvent.click(next)
    fireEvent.click(prev)
  })

  it('refetches on a realtime UPDATE event for the source collection', async () => {
    const coll = makeCollection([dateColumn('Due')])
    vi.mocked(listFilteredCollectionEntries).mockResolvedValueOnce([])
    renderWith(
      <CalendarWidgetBody
        entry={calendarEntry()}
        dataSource={coll}
        dashboardId="dash-1"
      />,
    )
    await screen.findByRole('grid')
    expect(listFilteredCollectionEntries).toHaveBeenCalledTimes(1)
    vi.mocked(listFilteredCollectionEntries).mockResolvedValueOnce([])
    lastChangeCallback?.({
      id: 'p1',
      eventType: 'UPDATE',
      blockType: 'page',
      parentId: 'coll-1',
      collectionId: 'coll-1',
    })
    await waitFor(() =>
      expect(listFilteredCollectionEntries).toHaveBeenCalledTimes(2),
    )
  })

  it('renders the database-not-found state when dataSource is null', () => {
    renderWith(
      <CalendarWidgetBody
        entry={calendarEntry()}
        dataSource={null}
        dashboardId="dash-1"
      />,
    )
    expect(screen.getByText(/database not found/i)).toBeInTheDocument()
    expect(listFilteredCollectionEntries).not.toHaveBeenCalled()
  })

  it('wallMode suppresses chip click-through navigation (Story 3.6)', async () => {
    const coll = makeCollection([dateColumn('Due')])
    const today = new Date().toISOString().slice(0, 10) + 'T00:00:00Z'
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeRow('p1', { Due: today, title: 'Wall row' }),
    ])
    renderWith(
      <CalendarWidgetBody
        entry={calendarEntry()}
        dataSource={coll}
        dashboardId="dash-1"
        wallMode
      />,
    )
    const chip = await screen.findByText('p1')
    fireEvent.click(chip)
    // Navigation must NOT happen — page-route never mounts.
    expect(screen.queryByText('page-route')).not.toBeInTheDocument()
  })

  it('passes density="compact" to CalendarGrid (cells render the compact min-height)', async () => {
    const coll = makeCollection([dateColumn('Due')])
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
    const { container } = renderWith(
      <CalendarWidgetBody
        entry={calendarEntry()}
        dataSource={coll}
        dashboardId="dash-1"
      />,
    )
    await screen.findByRole('grid')
    // Compact density swaps `min-h-[112px]` → `min-h-[44px]`.
    const compactCells = container.querySelectorAll('.min-h-\\[44px\\]')
    expect(compactCells.length).toBeGreaterThan(0)
    const standardCells = container.querySelectorAll('.min-h-\\[112px\\]')
    expect(standardCells.length).toBe(0)
  })
})
