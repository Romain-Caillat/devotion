import { render, screen, fireEvent, waitFor, act } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import axe from 'axe-core'
import { MemoryRouter } from 'react-router'
import { Toaster } from 'sonner'
import { TableView } from './TableView'
import type { Block } from '@/lib/types'

// Inline `ApiError` class (hoisted via `vi.hoisted`) so `instanceof`
// inside TableView matches the class exported by the mocked
// `@/lib/api` module.
const { ApiError } = vi.hoisted(() => {
  class ApiError extends Error {
    readonly code: string
    readonly orphanProperty?: string
    constructor(message: string, code = 'UNKNOWN_ERROR', orphanProperty?: string) {
      super(message)
      this.name = 'ApiError'
      this.code = code
      this.orphanProperty = orphanProperty
    }
  }
  return { ApiError }
})

vi.mock('@/lib/api', () => ({
  ApiError,
  addProperty: vi.fn(),
  updatePropertyTags: vi.fn(),
  createEntry: vi.fn(),
  updateEntryValues: vi.fn(),
  listFilteredCollectionEntries: vi.fn(async () => []),
  updateViewConfig: vi.fn(),
  updateBlock: vi.fn(),
  getCollectionTotals: vi.fn(async () => ({})),
  updatePropertyCalculation: vi.fn(),
  deleteBlock: vi.fn(async () => undefined),
  duplicatePage: vi.fn(async () => ({})),
  deleteProperty: vi.fn(),
}))

// Stub the realtime subscription hook — Story 2.3 TableView uses it for
// refetch-on-blockChanged, but tests don't run a live urql client.
vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: vi.fn(),
}))

import { useState } from 'react'
import {
  createEntry,
  deleteProperty,
  duplicatePage,
  getCollectionTotals,
  listFilteredCollectionEntries,
  updateEntryValues,
  updateViewConfig,
} from '@/lib/api'

function makeView(id = 'view-uuid-1', properties: Record<string, unknown> = {}): Block {
  return {
    id,
    type: 'collection-view',
    parentId: 'collection-uuid-1',
    sortOrder: 0,
    version: 1,
    properties: { viewType: 'table', ...properties },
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

function makeCollection(schema: { name: string; type: string; [k: string]: unknown }[]): Block {
  return {
    id: 'collection-uuid-1',
    type: 'collection',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: 'My Database', schema },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-13T00:00:00Z',
    updatedAt: '2026-04-13T00:00:00Z',
  }
}

function makeEntry(id: string, title: string, values: Record<string, unknown> = {}): Block {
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

beforeEach(() => {
  vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
  vi.mocked(updateViewConfig).mockResolvedValue(makeView())
  vi.mocked(createEntry).mockReset()
  vi.mocked(updateEntryValues).mockReset()
})

describe('TableView', () => {
  it('renders the database title from properties.title', () => {
    const collection = makeCollection([{ name: 'Title', type: 'text' }])
    render(withRouter(<TableView collection={collection} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />))
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('My Database')
  })

  it('falls back to "Untitled database" when no title set', () => {
    const collection = makeCollection([{ name: 'Title', type: 'text' }])
    delete collection.properties.title
    render(withRouter(<TableView collection={collection} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />))
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent(
      'Untitled database',
    )
  })

  it('renders one column per schema entry plus the add-property toolbar button', () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
      { name: 'Due Date', type: 'date' },
    ])
    render(withRouter(<TableView collection={collection} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />))

    expect(screen.getByRole('columnheader', { name: 'Title' })).toBeInTheDocument()
    expect(screen.getByRole('columnheader', { name: 'Amount' })).toBeInTheDocument()
    expect(screen.getByRole('columnheader', { name: 'Due Date' })).toBeInTheDocument()
    // Add-property is a toolbar button outside <th>, not inside a column header.
    expect(screen.getByRole('button', { name: 'Add property' })).toBeInTheDocument()
    expect(screen.queryByRole('columnheader', { name: /add property/i })).toBeNull()
  })

  it('renders a "+ New" placeholder row that opens the inline new-row editor', async () => {
    const collection = makeCollection([{ name: 'Title', type: 'text' }])
    render(withRouter(<TableView collection={collection} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />))
    // Wait for entries fetch to settle.
    await waitFor(() => expect(listFilteredCollectionEntries).toHaveBeenCalled())
    const newRow = screen.getByRole('button', { name: 'Create new entry' })
    expect(newRow).toBeInTheDocument()
    expect(newRow).toHaveTextContent('+ New')
  })

  it('surfaces an error UI when properties.schema is malformed', () => {
    const collection = makeCollection([{ name: 'Title', type: 'text' }])
    // Simulate a backend regression returning an object instead of an array.
    ;(collection.properties as Record<string, unknown>).schema = { broken: true }
    render(withRouter(<TableView collection={collection} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />))
    expect(screen.getByRole('alert')).toHaveTextContent(/malformed/i)
  })

  it('passes axe-core accessibility check', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
    ])
    const { container } = render(
      withRouter(<TableView collection={collection} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />),
    )
    await waitFor(() => expect(listFilteredCollectionEntries).toHaveBeenCalled())
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })

  // ---------------------------------------------------------------------
  // Story 2.2 — column-header edit affordance + semantic-tag indicator
  // ---------------------------------------------------------------------

  it('untagged column header has a bare "Edit property X" accessible name', () => {
    const collection = makeCollection([{ name: 'Title', type: 'text' }])
    render(withRouter(<TableView collection={collection} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />))
    const button = screen.getByRole('button', { name: 'Edit property Title' })
    expect(button).toBeInTheDocument()
  })

  it('tagged column header surfaces the semantic tags in the accessible name', () => {
    const collection: Block = {
      ...makeCollection([]),
      properties: {
        schema: [
          { name: 'Title', type: 'text' },
          {
            name: 'Due Date',
            type: 'date',
            semanticTags: ['is-deadline'],
          },
        ],
      },
    }
    render(withRouter(<TableView collection={collection} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />))
    expect(
      screen.getByRole('button', {
        name: 'Edit property Due Date - marked as Deadline',
      }),
    ).toBeInTheDocument()
  })

  it('opens the edit-mode PropertyEditor when a column header button is clicked', async () => {
    const collection: Block = {
      ...makeCollection([]),
      properties: {
        schema: [
          { name: 'Title', type: 'text' },
          {
            name: 'Due Date',
            type: 'date',
            semanticTags: ['is-deadline'],
          },
        ],
      },
    }
    render(withRouter(<TableView collection={collection} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />))
    const button = screen.getByRole('button', {
      name: 'Edit property Due Date - marked as Deadline',
    })
    fireEvent.click(button)
    const nameInput = (await screen.findByPlaceholderText(
      'Property name',
    )) as HTMLInputElement
    expect(nameInput.value).toBe('Due Date')
    expect(nameInput.readOnly).toBe(true)
  })

  it('mixed tagged/untagged schema passes axe-core', async () => {
    const collection: Block = {
      ...makeCollection([]),
      properties: {
        schema: [
          { name: 'Title', type: 'text' },
          {
            name: 'Amount',
            type: 'number',
            semanticTags: ['is-amount'],
            behavioralTags: ['required'],
          },
        ],
      },
    }
    const { container } = render(
      withRouter(<TableView collection={collection} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />),
    )
    await waitFor(() => expect(listFilteredCollectionEntries).toHaveBeenCalled())
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })

  // ---------------------------------------------------------------------
  // Story 2.3 — entries rendering + inline new row + cell editing
  // ---------------------------------------------------------------------

  it('renders one row per entry returned by listFilteredCollectionEntries', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
    ])
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Rent', { Amount: 1200 }),
      makeEntry('e2', 'Internet', { Amount: 40 }),
    ])
    render(withRouter(<TableView collection={collection} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />))

    expect(
      await screen.findByRole('link', { name: 'Open entry Rent' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Open entry Internet' }),
    ).toBeInTheDocument()
  })

  it('the title cell carries the entry menu; editable cells keep the native one', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
    ])
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Rent', { Amount: 1200 }),
    ])
    render(withRouter(<TableView collection={collection} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />))

    const title = await screen.findByRole('link', { name: 'Open entry Rent' })
    fireEvent.contextMenu(screen.getByLabelText('Amount for entry Rent'))
    expect(screen.queryByRole('menu')).toBeNull()

    fireEvent.contextMenu(title)
    await screen.findByRole('menu')
    expect(screen.getAllByRole('menuitem').map((i) => i.textContent)).toEqual([
      'Open',
      'Duplicate',
      'Delete',
    ])
    vi.mocked(listFilteredCollectionEntries).mockClear()
    fireEvent.click(screen.getByRole('menuitem', { name: 'Duplicate' }))
    await waitFor(() => expect(duplicatePage).toHaveBeenCalledWith('e1'))
    await waitFor(() => expect(listFilteredCollectionEntries).toHaveBeenCalled())
  })

  it('opens an inline new-row with a Title input when "+ New" is clicked', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
    ])
    render(withRouter(<TableView collection={collection} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />))

    await waitFor(() => expect(listFilteredCollectionEntries).toHaveBeenCalled())
    fireEvent.click(screen.getByRole('button', { name: 'Create new entry' }))

    const titleInput = await screen.findByLabelText('Title for new entry')
    expect(titleInput).toBeInTheDocument()
    expect(titleInput.tagName).toBe('INPUT')
  })

  it('commits the inline row via createEntry on Enter and re-opens a fresh row', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
    ])
    const newEntry = makeEntry('e-new', 'Rent', { Amount: 1200 })
    vi.mocked(createEntry).mockResolvedValue(newEntry)
    render(withRouter(<TableView collection={collection} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />))

    await waitFor(() => expect(listFilteredCollectionEntries).toHaveBeenCalled())
    fireEvent.click(screen.getByRole('button', { name: 'Create new entry' }))

    const titleInput = await screen.findByLabelText('Title for new entry')
    fireEvent.change(titleInput, { target: { value: 'Rent' } })
    fireEvent.keyDown(titleInput, { key: 'Enter' })

    await waitFor(() =>
      expect(createEntry).toHaveBeenCalledWith(collection.id, {
        title: 'Rent',
        values: undefined,
      }, expect.any(String)),
    )

    // After a successful create, a fresh inline row is re-offered (AC2).
    await waitFor(() =>
      expect(screen.getByLabelText('Title for new entry')).toBeInTheDocument(),
    )
  })

  it('surfaces cell-level edit commits via updateEntryValues', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
    ])
    const entry = makeEntry('e1', 'Rent', { Amount: 1200 })
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([entry])
    vi.mocked(updateEntryValues).mockResolvedValue({
      ...entry,
      properties: { title: 'Rent', values: { Amount: 1500 } },
    })
    render(withRouter(<TableView collection={collection} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />))

    const amountCell = await screen.findByRole('button', {
      name: 'Amount for entry Rent',
    })
    fireEvent.click(amountCell)

    const amountInput = await screen.findByLabelText('Amount for entry Rent')
    fireEvent.change(amountInput, { target: { value: '1500' } })
    fireEvent.keyDown(amountInput, { key: 'Enter' })

    await waitFor(() =>
      expect(updateEntryValues).toHaveBeenCalledWith(entry.id, { Amount: 1500 }),
    )
  })

  it('surfaces inline-row errors under the row when createEntry rejects', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
    ])
    vi.mocked(createEntry).mockRejectedValue(
      new ApiError("Invalid value for 'Amount': not finite", 'VALIDATION_ERROR'),
    )
    render(withRouter(<TableView collection={collection} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />))

    await waitFor(() => expect(listFilteredCollectionEntries).toHaveBeenCalled())
    fireEvent.click(screen.getByRole('button', { name: 'Create new entry' }))
    const titleInput = await screen.findByLabelText('Title for new entry')
    fireEvent.change(titleInput, { target: { value: 'Bad' } })
    fireEvent.keyDown(titleInput, { key: 'Enter' })

    // The server's English reason is for logs: the row says it in the reader's words.
    await waitFor(() => expect(screen.getByText('Failed to create entry')).toBeInTheDocument())
    expect(screen.queryByText(/not finite/)).not.toBeInTheDocument()
  })

  // ---------------------------------------------------------------------
  // Story 2.4 Task 11.5 — filter / sort / groupBy / debounce / orphan
  // ---------------------------------------------------------------------

  it('keeps the totals footer aligned with the header when the view hides a column', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Note', type: 'text' },
      { name: 'Amount', type: 'number', total: 'sum' },
    ])
    vi.mocked(getCollectionTotals).mockResolvedValue({ Amount: 42 })
    render(
      withRouter(
        <TableView
          collection={collection}
          viewBlock={makeView('view-uuid-1', {
            hiddenProperties: ['Note'],
            filters: [{ property: 'Amount', operator: 'gt', value: 0 }],
          })}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )

    const table = screen.getByRole('table', { name: 'Database table view' })
    const headers = table.querySelectorAll('thead th')
    await waitFor(() => expect(table.querySelector('tfoot')).not.toBeNull())
    const footerCells = table.querySelectorAll('tfoot td')
    expect(footerCells).toHaveLength(headers.length)
    expect(headers).toHaveLength(2)
    expect(screen.queryByLabelText('Total for Note')).toBeNull()
    // The total sits under its own column (the second visible one).
    await waitFor(() => expect(footerCells[1]).toHaveTextContent('42'))
    expect(headers[1]).toHaveTextContent('Amount')
    // Totals cover the rows the active view keeps.
    expect(getCollectionTotals).toHaveBeenCalledWith(collection.id, [
      { property: 'Amount', operator: 'gt', value: 0 },
    ])
  })

  it('realtime refetches with the view filters for this database and its rollup sources only', async () => {
    const { useBlockChangeSubscription } = await import('@/lib/useBlockChangeSubscription')
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Status', type: 'text' },
      {
        name: 'Open tasks',
        type: 'rollup',
        rollup: { sourceCollectionId: 'src-db', relationProperty: 'Project', function: 'count' },
      },
      // A rollup whose source the reader cannot see arrives without it.
      { name: 'Hidden', type: 'rollup', rollup: { relationProperty: 'X', function: 'count' } },
    ])
    const filters = [{ property: 'Status', operator: 'equals', value: 'open' }]
    render(
      withRouter(
        <TableView
          collection={collection}
          viewBlock={makeView('view-uuid-1', { filters })}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    await waitFor(() => expect(listFilteredCollectionEntries).toHaveBeenCalled())
    const calls = vi.mocked(useBlockChangeSubscription).mock.calls
    const onChange = () => calls[calls.length - 1][0]
    const event = (collectionId: string) => ({
      id: 'x',
      eventType: 'UPDATE' as const,
      blockType: 'page',
      parentId: collectionId,
      collectionId,
    })
    const refetches = async (collectionId: string) => {
      vi.mocked(listFilteredCollectionEntries).mockClear()
      act(() => onChange()(event(collectionId)))
      await new Promise((r) => setTimeout(r, 0))
      return vi.mocked(listFilteredCollectionEntries).mock.calls
    }

    const own = await refetches(collection.id)
    expect(own.length).toBeGreaterThan(0)
    expect(own[0]).toEqual([collection.id, expect.objectContaining({ filters })])
    expect((await refetches('src-db')).length).toBeGreaterThan(0)
    expect(await refetches('other-db')).toHaveLength(0)
  })

  it('passes the active filter through to listFilteredCollectionEntries', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Status', type: 'text' },
    ])
    const match = makeEntry('e1', 'Rent', { Status: 'paid' })
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([match])
    render(
      withRouter(
        <TableView
          collection={collection}
          viewBlock={makeView('view-uuid-1', {
            filters: [{ property: 'Status', operator: 'equals', value: 'paid' }],
          })}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )

    await waitFor(() => {
      expect(listFilteredCollectionEntries).toHaveBeenCalledWith(
        collection.id,
        expect.objectContaining({
          filters: [{ property: 'Status', operator: 'equals', value: 'paid' }],
        }),
      )
    })
    expect(
      await screen.findByRole('link', { name: 'Open entry Rent' }),
    ).toBeInTheDocument()
  })

  it('deleting a column the view sorts and filters by keeps the entries loading (polish-columns)', async () => {
    const before = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
    ])
    const after = makeCollection([{ name: 'Title', type: 'text' }])
    vi.mocked(deleteProperty).mockResolvedValue(after)
    vi.mocked(updateViewConfig).mockClear()
    const view = makeView('view-uuid-1', {
      filters: [{ property: 'Amount', operator: 'gt', value: 1 }],
      sorts: [{ property: 'Amount', direction: 'asc' }],
    })
    function Host() {
      const [collection, setCollection] = useState(before)
      return (
        <TableView collection={collection} viewBlock={view} onCollectionUpdated={setCollection} />
      )
    }
    render(withRouter(<Host />))

    fireEvent.contextMenu(screen.getByRole('button', { name: 'Edit property Amount' }))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete property' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Delete' }))

    await waitFor(() => expect(deleteProperty).toHaveBeenCalledWith(before.id, 'Amount'))
    await waitFor(() =>
      expect(vi.mocked(listFilteredCollectionEntries).mock.lastCall?.[1]).toMatchObject({
        filters: [],
        sorts: [],
      }),
    )
    expect(screen.queryByRole('button', { name: 'Edit property Amount' })).toBeNull()
    // The server already cleaned the stored view: nothing is saved.
    await act(async () => {
      await new Promise((r) => setTimeout(r, 450))
    })
    expect(updateViewConfig).not.toHaveBeenCalled()
  })

  it('renders rows in the server-returned sort order', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
    ])
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Rent', { Amount: 1200 }),
      makeEntry('e2', 'Gas', { Amount: 80 }),
      makeEntry('e3', 'Internet', { Amount: 40 }),
    ])
    render(
      withRouter(
        <TableView
          collection={collection}
          viewBlock={makeView('view-uuid-1', {
            sorts: [{ property: 'Amount', direction: 'desc' }],
          })}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )

    // Story 2.9 — entries are fetched after the 200 ms debounce, so
    // wait for the first link to render rather than for the call.
    await screen.findByRole('link', { name: 'Open entry Rent' })
    const links = screen
      .getAllByRole('link')
      .filter((l) => l.getAttribute('aria-label')?.startsWith('Open entry'))
    expect(links.map((l) => l.textContent)).toEqual(['Rent', 'Gas', 'Internet'])
  })

  it('renders group headers with aria-expanded when groupBy is active', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Status', type: 'select' },
    ])
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Rent', { Status: 'paid' }),
      makeEntry('e2', 'Gas', { Status: 'paid' }),
      makeEntry('e3', 'Internet', { Status: 'pending' }),
    ])
    render(
      withRouter(
        <TableView
          collection={collection}
          viewBlock={makeView('view-uuid-1', { groupBy: 'Status' })}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )

    await waitFor(() => expect(listFilteredCollectionEntries).toHaveBeenCalled())
    const paidToggle = await screen.findByRole('button', { name: 'Toggle group paid' })
    expect(paidToggle).toHaveAttribute('aria-expanded', 'true')
    fireEvent.click(paidToggle)
    expect(paidToggle).toHaveAttribute('aria-expanded', 'false')
  })

  it('debounces view-config edits and PATCHes once after 400ms (Task 11.5)', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Status', type: 'text' },
    ])
    // Start with a filter already in the view so we can trigger a
    // user edit via the chip × button, bypassing popover interaction
    // (which is slow/flaky under jsdom's portal + timers).
    render(
      withRouter(
        <TableView
          collection={collection}
          viewBlock={makeView('view-uuid-1', {
            filters: [{ property: 'Status', operator: 'equals', value: 'paid' }],
          })}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )

    // Wait for the initial load + chip render.
    const chip = await screen.findByRole('button', {
      name: /Remove filter: Status Equals/,
    })

    // Switch to fake timers AFTER the initial load resolves so we
    // can observe the 400 ms debounce deterministically.
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      fireEvent.click(chip)

      // Before 400ms: no PATCH.
      await act(async () => {
        vi.advanceTimersByTime(399)
      })
      expect(updateViewConfig).not.toHaveBeenCalled()

      // Crossing 400ms: exactly one PATCH with the empty filter list.
      await act(async () => {
        vi.advanceTimersByTime(2)
      })
      await vi.waitFor(() =>
        expect(updateViewConfig).toHaveBeenCalledTimes(1),
      )
      expect(updateViewConfig).toHaveBeenCalledWith(
        'view-uuid-1',
        expect.objectContaining({ filters: [] }),
      )
    } finally {
      vi.useRealTimers()
    }
  })

  it('orphan filter → toast + local removal; Undo refuses when property still absent (AC7)', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Status', type: 'text' },
    ])
    // Initial load: view already has a stale filter on `Ghost` (which
    // no longer exists in the schema). The GraphQL resolver rejects
    // with VALIDATION_ERROR_ORPHAN_PROPERTY.
    // First call rejects (orphan), second call (post-cleanup) succeeds.
    vi.mocked(listFilteredCollectionEntries)
      .mockRejectedValueOnce(
        new ApiError(
          "Unknown property 'Ghost' in filter #0",
          'VALIDATION_ERROR_ORPHAN_PROPERTY',
          'Ghost',
        ),
      )
      .mockResolvedValue([])
    render(
      withRouter(
        <TableView
          collection={collection}
          viewBlock={makeView('view-uuid-1', {
            filters: [{ property: 'Ghost', operator: 'equals', value: 'x' }],
          })}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )

    // The orphan toast appears.
    await screen.findByText(/Removed stale filter\/sort\/group referring to 'Ghost'/)

    // Ghost chip is no longer in the DOM (removed locally).
    expect(
      screen.queryByRole('button', { name: /Remove filter: Ghost Equals/ }),
    ).toBeNull()

    // Undo validates against the current schema — 'Ghost' is still
    // missing, so it does NOT restore; instead an error toast
    // explains why. This breaks the pre-fix infinite Undo loop.
    const undoButton = await screen.findByRole('button', { name: 'Undo' })
    fireEvent.click(undoButton)
    await screen.findByText(/Cannot restore: property 'Ghost' is still missing/)
    expect(
      screen.queryByRole('button', { name: /Remove filter: Ghost Equals/ }),
    ).toBeNull()
  })

  it('axe-core passes with filter / sort / group popovers opened in sequence (Task 11.6)', async () => {
    const collection = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Amount', type: 'number' },
      { name: 'Status', type: 'select' },
    ])
    render(withRouter(<TableView collection={collection} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />))
    // Wait for the view block to load so the toolbar leaves its
    // disabled fallback rendering (which uses inert spans instead of
    // the interactive popover triggers).
    await screen.findByRole('toolbar', { name: 'Database view controls' })

    // base-ui renders invisible focus-guard `<span role="button">`
    // sentinels around the trigger + inside the open popover for its
    // focus-trap. Axe flags them as "button without accessible name",
    // but they're neither visible nor keyboard-reachable in a way
    // that matters for users; excluding them reflects real a11y
    // without false positives.
    const runAxe = () =>
      axe.run({
        include: [['body']],
        exclude: [['[data-base-ui-focus-guard]']],
      } as unknown as string)

    // Open each popover in sequence; the DatabaseToolbar guarantees
    // only one is open at a time. We probe for a unique in-popover
    // element to confirm the portal mounted before axe runs.
    fireEvent.click(screen.getByRole('button', { name: 'Filter' }))
    await screen.findByRole('button', { name: /\+ Add filter/ })
    let results = await runAxe()
    expect(results.violations).toEqual([])

    fireEvent.click(screen.getByRole('button', { name: 'Sort' }))
    await screen.findByRole('button', { name: /\+ Add sort/ })
    results = await runAxe()
    expect(results.violations).toEqual([])

    fireEvent.click(screen.getByRole('button', { name: 'Group by' }))
    await screen.findByRole('combobox', { name: 'Group by property' })
    results = await runAxe()
    expect(results.violations).toEqual([])
  })

  // Story 2.9 — the saving-disabled banner moved to the parent
  // `DatabaseView`: when its `getOrCreateCollectionViewByViewType` call
  // fails, the parent never renders the child (the loading skeleton +
  // error banner stay above). The child no longer fetches, so this
  // test belongs at the parent level (DatabaseView.test.tsx) rather
  // than here. Removed.
})
