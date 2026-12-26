import { afterEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter, Routes, Route } from 'react-router'
import type { Block, WidgetLayoutEntry } from '@/lib/types'
import type { BlockChangeEvent } from '@/lib/useBlockChangeSubscription'

// `useBlockChangeSubscription` is hoisted so individual tests can grab
// the registered callback and fire synthetic events.
let lastChangeCallback: ((event: BlockChangeEvent) => void) | null = null
vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: (cb: (event: BlockChangeEvent) => void) => {
    lastChangeCallback = cb
  },
}))

vi.mock('@/lib/api', () => ({
  listFilteredCollectionEntries: vi.fn(),
  createEntry: vi.fn(),
  updateEntryValues: vi.fn(),
  // apiErrorMessage checks `instanceof ApiError`; the mock must export it.
  ApiError: class ApiError extends Error {
    code?: string
  },
}))

import { ApiError, listFilteredCollectionEntries, createEntry, updateEntryValues } from '@/lib/api'
import { ListWidgetBody } from './ListWidgetBody'

afterEach(() => {
  vi.clearAllMocks()
  lastChangeCallback = null
})

const collection: Block = {
  id: 'coll-1',
  type: 'collection',
  parentId: null,
  sortOrder: 0,
  version: 1,
  properties: { title: 'Tasks' },
  alive: true,
  createdBy: null,
  updatedBy: null,
  createdAt: '',
  updatedAt: '',
}

function entryFor(id = 'coll-1'): WidgetLayoutEntry {
  return {
    id: 'w-list',
    type: 'list',
    dataSourceId: id,
    x: 0,
    y: 0,
    w: 2,
    h: 3,
    config: {},
  }
}

function makeEntry(id: string, title: string): Block {
  return {
    id,
    type: 'page',
    parentId: 'coll-1',
    sortOrder: 0,
    version: 1,
    properties: { title },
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

describe('ListWidgetBody (Story 3.3)', () => {
  it('shows the skeleton, then the entries from listFilteredCollectionEntries', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('p1', 'First'),
      makeEntry('p2', 'Second'),
    ])
    renderWith(<ListWidgetBody entry={entryFor()} dataSource={collection} />)
    expect(await screen.findByText('First')).toBeInTheDocument()
    expect(screen.getByText('Second')).toBeInTheDocument()
  })

  it('caps the visible list at 20 entries', async () => {
    const fakes = Array.from({ length: 25 }, (_, i) => makeEntry(`p${i}`, `Row ${i}`))
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue(fakes)
    renderWith(<ListWidgetBody entry={entryFor()} dataSource={collection} />)
    await screen.findByText('Row 0')
    expect(screen.getByText('Row 19')).toBeInTheDocument()
    expect(screen.queryByText('Row 20')).toBeNull()
  })

  it('shows the newest entries first, even past the cap', async () => {
    const fakes = Array.from({ length: 25 }, (_, i) => ({
      ...makeEntry(`p${i}`, `Row ${i}`),
      createdAt: new Date(Date.UTC(2026, 0, i + 1)).toISOString(),
    }))
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue(fakes)
    renderWith(<ListWidgetBody entry={entryFor()} dataSource={collection} />)
    const rows = await screen.findAllByText(/^Row /)
    expect(rows).toHaveLength(20)
    expect(rows[0]).toHaveTextContent('Row 24')
    expect(screen.queryByText('Row 0')).toBeNull()
  })

  it('clicking an entry navigates to /page/<id>', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([makeEntry('p1', 'First')])
    renderWith(<ListWidgetBody entry={entryFor()} dataSource={collection} />)
    fireEvent.click(await screen.findByRole('button', { name: /first/i }))
    expect(await screen.findByText('page-route')).toBeInTheDocument()
  })

  it('Enter inside QuickAddInput calls createEntry with the typed title', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
    vi.mocked(createEntry).mockResolvedValue(makeEntry('new', 'My new entry'))
    renderWith(<ListWidgetBody entry={entryFor()} dataSource={collection} />)
    const input = (await screen.findByPlaceholderText(/add an entry/i)) as HTMLInputElement
    fireEvent.change(input, { target: { value: 'My new entry' } })
    fireEvent.keyDown(input, { key: 'Enter' })
    await waitFor(() => {
      expect(createEntry).toHaveBeenCalledWith('coll-1', { title: 'My new entry' })
    })
  })

  it('refetches when the realtime subscription fires for a matching collectionId + page block', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValueOnce([
      makeEntry('p1', 'Round1'),
    ])
    renderWith(<ListWidgetBody entry={entryFor()} dataSource={collection} />)
    await screen.findByText('Round1')
    expect(listFilteredCollectionEntries).toHaveBeenCalledTimes(1)
    vi.mocked(listFilteredCollectionEntries).mockResolvedValueOnce([
      makeEntry('p2', 'Round2'),
    ])
    lastChangeCallback?.({
      id: 'p1',
      eventType: 'UPDATE',
      blockType: 'page',
      parentId: 'coll-1',
      collectionId: 'coll-1',
    })
    await waitFor(() => {
      expect(listFilteredCollectionEntries).toHaveBeenCalledTimes(2)
    })
    await screen.findByText('Round2')
  })

  it('ignores realtime UPDATE for a different collectionId', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValueOnce([])
    renderWith(<ListWidgetBody entry={entryFor()} dataSource={collection} />)
    await screen.findByPlaceholderText(/add an entry/i)
    expect(listFilteredCollectionEntries).toHaveBeenCalledTimes(1)
    lastChangeCallback?.({
      id: 'other',
      eventType: 'UPDATE',
      blockType: 'page',
      parentId: 'other-coll',
      collectionId: 'other-coll',
    })
    // No additional refetch.
    expect(listFilteredCollectionEntries).toHaveBeenCalledTimes(1)
  })

  it('ignores realtime events of non-page block types (e.g. schema mutations)', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValueOnce([])
    renderWith(<ListWidgetBody entry={entryFor()} dataSource={collection} />)
    await screen.findByPlaceholderText(/add an entry/i)
    expect(listFilteredCollectionEntries).toHaveBeenCalledTimes(1)
    lastChangeCallback?.({
      id: 'coll-1',
      eventType: 'UPDATE',
      blockType: 'collection',
      parentId: null,
      collectionId: 'coll-1',
    })
    expect(listFilteredCollectionEntries).toHaveBeenCalledTimes(1)
  })

  it('renders an inline alert + Retry button on fetch failure', async () => {
    vi.mocked(listFilteredCollectionEntries).mockRejectedValue(new Error('Network down'))
    renderWith(<ListWidgetBody entry={entryFor()} dataSource={collection} />)
    expect(await screen.findByRole('alert')).toHaveTextContent('Failed to load entries')
    expect(screen.getByRole('button', { name: /retry/i })).toBeInTheDocument()
  })

  it('keeps the entries when a refresh gets no answer, drops them when it is refused', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValueOnce([makeEntry('p1', 'First')])
    renderWith(<ListWidgetBody entry={entryFor()} dataSource={collection} />)
    await screen.findByText('First')
    const change = { id: 'p1', eventType: 'UPDATE', blockType: 'page', parentId: 'coll-1', collectionId: 'coll-1' } as const
    // What a network cut looks like once through `graphqlApiError`.
    const failure = (code: string) => Object.assign(new ApiError('no'), { code })
    vi.mocked(listFilteredCollectionEntries)
      .mockRejectedValueOnce(failure('UNKNOWN_ERROR'))
      .mockRejectedValueOnce(failure('OFFLINE_UNAVAILABLE'))
    lastChangeCallback?.(change)
    await screen.findByText(/not up to date/i)
    lastChangeCallback?.(change)
    await waitFor(() => expect(listFilteredCollectionEntries).toHaveBeenCalledTimes(3))
    expect(await screen.findByText(/not up to date/i)).toBeInTheDocument()
    expect(screen.getByText('First')).toBeInTheDocument()
    vi.mocked(listFilteredCollectionEntries).mockRejectedValueOnce(failure('NOT_FOUND'))
    lastChangeCallback?.(change)
    expect(await screen.findByRole('alert')).toBeInTheDocument()
    expect(screen.queryByText('First')).toBeNull()
  })

  describe('columns', () => {
    const withColumns: Block = {
      ...collection,
      properties: {
        title: 'Tasks',
        schema: [
          { name: 'Paid', type: 'boolean' },
          { name: 'State', type: 'select', options: [{ id: 's', name: 'Late', color: 'red' }] },
          { name: 'Due', type: 'date' },
        ],
      },
    }
    const row: Block = {
      ...makeEntry('p1', 'First'),
      properties: { title: 'First', values: { State: 'Late', Due: '2020-05-04T00:00:00Z' } },
    }

    it('shows the status and the date, and only the date one unit wide', async () => {
      vi.mocked(listFilteredCollectionEntries).mockResolvedValue([row])
      const { unmount } = renderWith(<ListWidgetBody entry={entryFor()} dataSource={withColumns} />)
      expect(await screen.findByText('Late')).toBeInTheDocument()
      expect(screen.getByText('4 May 2020')).toBeInTheDocument()
      unmount()
      renderWith(<ListWidgetBody entry={{ ...entryFor(), w: 1 }} dataSource={withColumns} />)
      expect(await screen.findByText('4 May 2020')).toBeInTheDocument()
      expect(screen.queryByText('Late')).toBeNull()
    })

    it('ticks at once, and unticks when the server refuses', async () => {
      vi.mocked(listFilteredCollectionEntries).mockResolvedValue([row])
      let refuse!: (err: Error) => void
      vi.mocked(updateEntryValues).mockReturnValue(new Promise((_, reject) => (refuse = reject)))
      renderWith(<ListWidgetBody entry={entryFor()} dataSource={withColumns} />)
      const box = await screen.findByRole('checkbox', { name: 'Paid: First' })
      fireEvent.click(box)
      expect(updateEntryValues).toHaveBeenCalledWith('p1', { Paid: true })
      expect(box).toBeChecked()
      refuse(new Error('no'))
      await waitFor(() => expect(box).not.toBeChecked())
    })

    it('cannot be ticked on a read-only surface', async () => {
      vi.mocked(listFilteredCollectionEntries).mockResolvedValue([row])
      renderWith(<ListWidgetBody entry={entryFor()} dataSource={withColumns} readOnly />)
      fireEvent.click(await screen.findByRole('checkbox'))
      expect(updateEntryValues).not.toHaveBeenCalled()
    })
  })

  it('says how many entries it leaves out, with a link to them all', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue(
      Array.from({ length: 25 }, (_, i) => makeEntry(`p${i}`, `Row ${i}`)),
    )
    renderWith(<ListWidgetBody entry={entryFor()} dataSource={collection} />)
    expect(await screen.findByText('20 of 25')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: /see all of tasks/i })).toHaveAttribute('href', '/database/coll-1')
  })

  it('renders the database-not-found empty state when dataSource is null', () => {
    renderWith(<ListWidgetBody entry={entryFor()} dataSource={null} />)
    expect(screen.getByText(/database not found/i)).toBeInTheDocument()
    expect(listFilteredCollectionEntries).not.toHaveBeenCalled()
  })

  describe('wall mode (Story 3.6)', () => {
    it('applies min-h-[66px] on the QuickAddInput when wallMode is true', async () => {
      vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
      renderWith(
        <ListWidgetBody
          entry={entryFor()}
          dataSource={collection}
          wallMode
        />,
      )
      const input = await screen.findByPlaceholderText(/add an entry/i)
      expect(input.className).toContain('min-h-[66px]')
    })

    it('does NOT apply min-h-[66px] in standard mode (regression gate)', async () => {
      vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
      renderWith(<ListWidgetBody entry={entryFor()} dataSource={collection} />)
      const input = await screen.findByPlaceholderText(/add an entry/i)
      expect(input.className).not.toContain('min-h-[66px]')
    })

    it('wallMode suppresses row click navigation', async () => {
      vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
        makeEntry('p1', 'First'),
      ])
      renderWith(
        <ListWidgetBody
          entry={entryFor()}
          dataSource={collection}
          wallMode
        />,
      )
      fireEvent.click(await screen.findByRole('button', { name: /first/i }))
      // Standard mode would navigate to /page/<id>; wall mode is a
      // no-op so the page-route never mounts.
      expect(screen.queryByText('page-route')).not.toBeInTheDocument()
    })
  })
})
