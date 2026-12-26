import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import { MemoryRouter, Routes, Route } from 'react-router'
import { Toaster } from 'sonner'
import { DatabaseView } from './DatabaseView'
import { GuestBaseContext } from '@/lib/entryPath'
import type { Block, ViewType } from '@/lib/types'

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
  updatePropertyTags: vi.fn(),
  updatePropertyOptions: vi.fn(),
  createEntry: vi.fn(),
  updateEntryValues: vi.fn(),
  listFilteredCollectionEntries: vi.fn(async () => []),
  getCollectionViews: vi.fn(),
  setActiveView: vi.fn(),
  createView: vi.fn(),
  renameView: vi.fn(),
  duplicateView: vi.fn(),
  deleteView: vi.fn(),
  reorderViews: vi.fn(),
  getBlockGql: vi.fn(),
  updateViewConfig: vi.fn(),
  deleteProperty: vi.fn(),
  // Story 4.3 — `<DatabaseView>` mounts `<ShareDialog>` and reads the
  // caller's effective role. Default to 'none' so the Share trigger
  // stays hidden in these tests.
  getEffectiveRoleOnBlock: vi.fn().mockResolvedValue('none'),
  listPermissionsByObjectGql: vi.fn().mockResolvedValue([]),
  listUsers: vi.fn().mockResolvedValue([]),
}))

vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: vi.fn(),
}))

import {
  createView,
  deleteProperty,
  getBlockGql,
  getCollectionViews,
  getEffectiveRoleOnBlock,
  listFilteredCollectionEntries,
  setActiveView,
  updateViewConfig,
} from '@/lib/api'

function makeCollection(
  schema?: Array<{ name: string; type: string; options?: unknown[] }>,
  activeViewId?: string,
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
        schema ?? [
          { name: 'Title', type: 'text' },
          { name: 'Status', type: 'select', options: [{ id: 'a', name: 'To do', color: 'gray' }] },
        ],
      ...(activeViewId ? { activeViewId } : {}),
    },
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-13T00:00:00Z',
    updatedAt: '2026-04-13T00:00:00Z',
  }
}

function makeView(
  viewType: ViewType,
  overrides: { id?: string; name?: string; sortOrder?: number; props?: Record<string, unknown> } = {},
): Block {
  return {
    id: overrides.id ?? 'view-uuid-1',
    type: 'collection-view',
    parentId: 'collection-uuid-1',
    sortOrder: overrides.sortOrder ?? 0,
    version: 1,
    properties: { viewType, ...(overrides.name ? { name: overrides.name } : {}), ...overrides.props },
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-13T00:00:00Z',
    updatedAt: '2026-04-13T00:00:00Z',
  }
}

function routed() {
  return (
    <MemoryRouter initialEntries={['/database/collection-uuid-1']}>
      <main>
        <Routes>
          <Route path="/database/:id" element={<DatabaseView />} />
        </Routes>
      </main>
      <Toaster />
    </MemoryRouter>
  )
}

function withRouter(viewType: ViewType, collection?: Block) {
  vi.mocked(getBlockGql).mockResolvedValue(collection ?? makeCollection())
  vi.mocked(getCollectionViews).mockResolvedValue([makeView(viewType)])
  vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
  return routed()
}

beforeEach(() => {
  vi.mocked(getBlockGql).mockReset()
  vi.mocked(getCollectionViews).mockReset()
  vi.mocked(setActiveView).mockReset()
  vi.mocked(createView).mockReset()
  vi.mocked(updateViewConfig).mockReset()
  vi.mocked(listFilteredCollectionEntries).mockReset()
  vi.mocked(getEffectiveRoleOnBlock).mockResolvedValue('none')
})

describe('deleting a column (polish-columns)', () => {
  it('takes the views again, since the server rewrote the ones that named it', async () => {
    render(withRouter('table'))
    fireEvent.contextMenu(await screen.findByRole('button', { name: 'Edit property Status' }))
    vi.mocked(deleteProperty).mockResolvedValue(makeCollection([{ name: 'Title', type: 'text' }]))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete property' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Delete' }))
    await waitFor(() => expect(getCollectionViews).toHaveBeenCalledTimes(2))
    expect(screen.queryByRole('button', { name: 'Edit property Status' })).toBeNull()
  })
})

describe('a reader or a guest', () => {
  const row = {
    ...makeCollection(),
    id: 'entry-1',
    type: 'page',
    parentId: 'collection-uuid-1',
    properties: { title: 'Rent', values: { Status: 'To do' } },
  } as Block

  it('gets the values as text and a mention once the server says viewer', async () => {
    vi.mocked(getEffectiveRoleOnBlock).mockResolvedValue('viewer')
    const ui = withRouter('table')
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([row])
    render(ui)
    expect(await screen.findByText('Read only')).toBeInTheDocument()
    expect(await screen.findByText('To do')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /New entry|Create new entry|Add property|Edit property/ })).toBeNull()
  })

  it('stays editable while the role is unknown', async () => {
    render(withRouter('table'))
    expect(await screen.findByRole('button', { name: 'Edit property Status' })).toBeInTheDocument()
    expect(screen.queryByText('Read only')).toBeNull()
  })

  it.each(['gallery', 'kanban'] as const)('offers no new card in a %s', async (type) => {
    vi.mocked(getEffectiveRoleOnBlock).mockResolvedValue('viewer')
    render(withRouter(type))
    expect(await screen.findByText('Read only')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /new/i })).toBeNull()
  })

  it('opens an entry inside the share', async () => {
    const ui = withRouter('table')
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([row])
    render(<GuestBaseContext.Provider value="/share/tok">{ui}</GuestBaseContext.Provider>)
    expect(await screen.findByRole('link', { name: /Rent/ })).toHaveAttribute('href', '/share/tok/block/entry-1')
    expect(screen.queryByRole('button', { name: 'Edit property Status' })).toBeNull()
  })
})

describe('DatabaseView dispatch (Story 2.5 review M4)', () => {
  it('renders KanbanView when the open view is a kanban', async () => {
    render(withRouter('kanban'))
    await waitFor(() =>
      expect(screen.getByRole('region', { name: /Kanban board/i })).toBeInTheDocument(),
    )
    // TableView's `<table aria-label="Database table view">` must NOT
    // be present.
    expect(screen.queryByRole('table', { name: /Database table view/i })).toBeNull()
  })

  it('renders TableView when the open view is a table', async () => {
    render(withRouter('table'))
    await waitFor(() =>
      expect(screen.getByRole('table', { name: /Database table view/i })).toBeInTheDocument(),
    )
    expect(screen.queryByRole('region', { name: /Kanban board/i })).toBeNull()
  })

  it('renders GalleryView when the open view is a gallery (Story 2.7)', async () => {
    render(withRouter('gallery'))
    await waitFor(() =>
      expect(screen.getByLabelText(/Gallery of \d+ entries/i)).toBeInTheDocument(),
    )
    expect(screen.queryByRole('table', { name: /Database table view/i })).toBeNull()
    expect(screen.queryByRole('region', { name: /Kanban board/i })).toBeNull()
  })

  it('renders TimelineView when the open view is a timeline (Story 2.8)', async () => {
    const collectionWithDate = makeCollection([
      { name: 'Title', type: 'text' },
      { name: 'Due', type: 'date' },
    ])
    render(withRouter('timeline', collectionWithDate))
    await waitFor(() =>
      expect(
        screen.getByRole('region', { name: /Timeline of/i }),
      ).toBeInTheDocument(),
    )
    expect(screen.queryByRole('table', { name: /Database table view/i })).toBeNull()
    expect(screen.queryByRole('region', { name: /Kanban board/i })).toBeNull()
  })
})

/**
 * `databases/manage-named-views` — several named views of the same
 * database, including two of the same presentation.
 */
describe('DatabaseView — named views', () => {
  const thisWeek = makeView('table', {
    id: 'view-week',
    name: 'This week',
    props: { filters: [{ property: 'Status', operator: 'equals', value: 'To do' }] },
  })
  const archived = makeView('table', {
    id: 'view-archived',
    name: 'Archived',
    sortOrder: 1,
    props: { filters: [{ property: 'Status', operator: 'is_empty' }] },
  })

  function setup(activeViewId?: string) {
    vi.mocked(getBlockGql).mockResolvedValue(makeCollection(undefined, activeViewId))
    vi.mocked(getCollectionViews).mockResolvedValue([thisWeek, archived])
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
    vi.mocked(updateViewConfig).mockImplementation(async (id) =>
      id === thisWeek.id ? thisWeek : archived,
    )
    return render(routed())
  }

  function lastEntriesQueryFilters() {
    const calls = vi.mocked(listFilteredCollectionEntries).mock.calls
    return calls[calls.length - 1][1].filters
  }

  it('reopens the remembered view, each table with its own name and filters', async () => {
    setup('view-archived')
    await waitFor(() =>
      expect(screen.getByRole('tab', { name: 'Archived' })).toHaveAttribute('aria-selected', 'true'),
    )
    expect(screen.getByRole('tab', { name: 'This week' })).toBeInTheDocument()
    await waitFor(() =>
      expect(lastEntriesQueryFilters()).toEqual([{ property: 'Status', operator: 'is_empty' }]),
    )

    fireEvent.click(screen.getByRole('tab', { name: 'This week' }))
    await waitFor(() =>
      expect(lastEntriesQueryFilters()).toEqual([
        { property: 'Status', operator: 'equals', value: 'To do' },
      ]),
    )
  })

  it('falls back to the first view when the remembered one is gone', async () => {
    setup('view-deleted-elsewhere')
    await waitFor(() =>
      expect(screen.getByRole('tab', { name: 'This week' })).toHaveAttribute('aria-selected', 'true'),
    )
  })

  it('an edit pending on one table is saved to that table, never to the one switched to', async () => {
    setup('view-week')
    const chip = await screen.findByRole('button', { name: /Remove filter: Status/i })
    // Edit "This week" (drop its filter) and switch before the 400 ms
    // save debounce fires.
    fireEvent.click(chip)
    fireEvent.click(screen.getByRole('tab', { name: 'Archived' }))

    await waitFor(() =>
      expect(updateViewConfig).toHaveBeenCalledWith(
        'view-week',
        expect.objectContaining({ filters: [] }),
      ),
    )
    // Give the debounce time to (wrongly) fire on the other view.
    await new Promise((r) => setTimeout(r, 600))
    expect(vi.mocked(updateViewConfig).mock.calls.some(([id]) => id === 'view-archived')).toBe(false)
  })

  it('remembers the view an editor switches to', async () => {
    vi.mocked(getEffectiveRoleOnBlock).mockResolvedValue('editor')
    vi.mocked(setActiveView).mockResolvedValue(makeCollection(undefined, 'view-archived'))
    setup('view-week')
    fireEvent.click(await screen.findByRole('tab', { name: 'Archived' }))
    await waitFor(() =>
      expect(setActiveView).toHaveBeenCalledWith('collection-uuid-1', 'view-archived'),
    )
  })

  it('does not try to save the open view for someone who cannot edit', async () => {
    setup('view-week')
    fireEvent.click(await screen.findByRole('tab', { name: 'Archived' }))
    await new Promise((r) => setTimeout(r, 600))
    expect(setActiveView).not.toHaveBeenCalled()
    // Nor offer to manage views.
    expect(screen.queryByRole('button', { name: 'Add a view' })).toBeNull()
  })

  it('adds a second table next to the others and opens it', async () => {
    vi.mocked(getEffectiveRoleOnBlock).mockResolvedValue('editor')
    vi.mocked(setActiveView).mockResolvedValue(makeCollection())
    vi.mocked(createView).mockResolvedValue(
      makeView('table', { id: 'view-new', name: 'Table', sortOrder: 2 }),
    )
    setup('view-week')
    fireEvent.click(await screen.findByRole('button', { name: 'Add a view' }))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Table' }))

    await waitFor(() =>
      expect(screen.getByRole('tab', { name: 'Table' })).toHaveAttribute('aria-selected', 'true'),
    )
    expect(createView).toHaveBeenCalledWith('collection-uuid-1', 'table')
    expect(screen.getAllByRole('tab')).toHaveLength(3)
  })
})

describe('the browser tab', () => {
  it('names a database opened as its own screen', async () => {
    render(withRouter('table'))
    await screen.findByRole('heading', { name: 'Tasks' })
    expect(document.title).toBe('Tasks · Devotion')
  })

  it('leaves the tab to the page a database is embedded in', async () => {
    document.title = 'Groceries · Devotion'
    vi.mocked(getBlockGql).mockResolvedValue(makeCollection())
    vi.mocked(getCollectionViews).mockResolvedValue([makeView('table')])
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
    const { unmount } = render(
      <MemoryRouter initialEntries={['/page/host-page']}>
        <DatabaseView blockId="collection-uuid-1" embedded />
      </MemoryRouter>,
    )
    await screen.findByRole('heading', { name: 'Tasks' })
    expect(document.title).toBe('Groceries · Devotion')
    unmount()
    expect(document.title).toBe('Groceries · Devotion')
  })
})

/**
 * `databases/nest-in-pages` — a database marker left in a page body
 * after its collection was deleted must show "Database deleted" in
 * place, not the routed "Database not found / Back to home" panel that
 * would offer to navigate the user out of the page they are reading.
 *
 * The distinction that matters: only a genuine NOT_FOUND substitutes the
 * fallback. A transient failure must keep Retry, otherwise the user is
 * told their data was deleted because the network blipped.
 */
describe('DatabaseView — notFoundFallback (embedded surface)', () => {
  function renderEmbedded(rejection: Error) {
    vi.mocked(getBlockGql).mockRejectedValue(rejection)
    return render(
      <MemoryRouter initialEntries={['/page/host-page']}>
        <main>
          <DatabaseView
            blockId="collection-uuid-1"
            notFoundFallback={<div>Database deleted</div>}
          />
        </main>
        <Toaster />
      </MemoryRouter>,
    )
  }

  it('shows the fallback instead of the routed panel when the collection is gone', async () => {
    renderEmbedded(new ApiError('Block not found', 'NOT_FOUND'))
    await waitFor(() => {
      expect(screen.getByText('Database deleted')).toBeInTheDocument()
    })
    expect(screen.queryByRole('button', { name: 'Retry' })).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Back to home' })).not.toBeInTheDocument()
  })

  it('keeps the recoverable Retry panel on a transient failure', async () => {
    renderEmbedded(new ApiError('Network request failed', 'UNKNOWN_ERROR'))
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Retry' })).toBeInTheDocument()
    })
    expect(screen.queryByText('Database deleted')).not.toBeInTheDocument()
  })

  it('still shows the routed panel when no fallback is supplied', async () => {
    vi.mocked(getBlockGql).mockRejectedValue(new ApiError('Block not found', 'NOT_FOUND'))
    render(
      <MemoryRouter initialEntries={['/database/collection-uuid-1']}>
        <main>
          <Routes>
            <Route path="/database/:id" element={<DatabaseView />} />
          </Routes>
        </main>
        <Toaster />
      </MemoryRouter>,
    )
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Retry' })).toBeInTheDocument()
    })
  })
})
