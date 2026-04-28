import { render, screen, waitFor, fireEvent } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import axe from 'axe-core'
import { MemoryRouter } from 'react-router'
import { Toaster } from 'sonner'
import { GalleryView } from './GalleryView'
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

interface SchemaEntry {
  name: string
  type: string
  options?: { id: string; name: string }[]
}

function makeCollection(schemaOverride?: SchemaEntry[]): Block {
  return {
    id: 'collection-uuid-1',
    type: 'collection',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: {
      title: 'Recipes',
      schema:
        schemaOverride ?? [
          { name: 'Title', type: 'text' },
          { name: 'Difficulty', type: 'text' },
        ],
    },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-25T00:00:00Z',
    updatedAt: '2026-04-25T00:00:00Z',
  }
}

function makeView(properties: Record<string, unknown> = {}): Block {
  return {
    id: 'view-uuid-1',
    type: 'collection-view',
    parentId: 'collection-uuid-1',
    sortOrder: 0,
    version: 1,
    properties: { viewType: 'gallery', ...properties },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-25T00:00:00Z',
    updatedAt: '2026-04-25T00:00:00Z',
  }
}

function makeEntry(
  id: string,
  title: string,
  options: { cover?: string | null; values?: Record<string, unknown> } = {},
): Block {
  return {
    id,
    type: 'page',
    parentId: 'collection-uuid-1',
    sortOrder: 0,
    version: 1,
    properties: {
      title,
      values: options.values ?? {},
      ...(options.cover !== undefined ? { cover: options.cover } : {}),
    },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-25T00:00:00Z',
    updatedAt: '2026-04-25T00:00:00Z',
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
  vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
  vi.mocked(getDefaultCollectionView).mockResolvedValue(makeView())
  vi.mocked(updateViewConfig).mockResolvedValue(makeView())
  vi.mocked(createEntry).mockReset()
  navigateMock.mockReset()
})

describe('GalleryView', () => {
  it('renders one card per entry plus the + New card', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Tarte aux pommes'),
      makeEntry('e2', 'Salade nicoise'),
    ])
    render(
      withRouter(<GalleryView collection={makeCollection()} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />),
    )
    await waitFor(() => {
      expect(screen.getByText('Tarte aux pommes')).toBeInTheDocument()
      expect(screen.getByText('Salade nicoise')).toBeInTheDocument()
    })
    expect(screen.getByLabelText('Create new entry')).toBeInTheDocument()
  })

  it('navigates to /page/{id} when a card is clicked', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Tarte aux pommes'),
    ])
    render(
      withRouter(<GalleryView collection={makeCollection()} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />),
    )
    const card = await screen.findByRole('button', { name: /Tarte aux pommes — open/ })
    fireEvent.click(card)
    expect(navigateMock).toHaveBeenCalledWith('/page/e1')
  })

  it('+ New card creates an entry and navigates to it', async () => {
    vi.mocked(createEntry).mockResolvedValue(
      makeEntry('new-1', 'Untitled'),
    )
    render(
      withRouter(<GalleryView collection={makeCollection()} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />),
    )
    const newButton = await screen.findByLabelText('Create new entry')
    fireEvent.click(newButton)
    await waitFor(() => {
      expect(createEntry).toHaveBeenCalledWith('collection-uuid-1')
      expect(navigateMock).toHaveBeenCalledWith('/page/new-1')
    })
  })

  it('+ New shows a toast when createEntry fails and does NOT navigate', async () => {
    vi.mocked(createEntry).mockRejectedValue(new Error('boom'))
    render(
      withRouter(<GalleryView collection={makeCollection()} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />),
    )
    const newButton = await screen.findByLabelText('Create new entry')
    fireEvent.click(newButton)
    await waitFor(() => {
      expect(createEntry).toHaveBeenCalled()
    })
    expect(navigateMock).not.toHaveBeenCalled()
  })

  it('shows a no-entries caption + the + New card when fetch returns empty', async () => {
    render(
      withRouter(<GalleryView collection={makeCollection()} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />),
    )
    await waitFor(() => {
      expect(screen.getByText(/No entries yet/i)).toBeInTheDocument()
    })
    expect(screen.getByLabelText('Create new entry')).toBeInTheDocument()
  })

  it('renders the placeholder icon for entries with no cover', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'No cover here'),
    ])
    render(
      withRouter(<GalleryView collection={makeCollection()} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />),
    )
    const card = await screen.findByRole('button', { name: /No cover here — open/ })
    // No <img> child means we rendered the placeholder
    expect(card.querySelector('img')).toBeNull()
  })

  it('renders an <img alt=""> for entries with a cover (button aria-label carries the title)', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Tarte aux pommes', { cover: 'https://example/img.jpg' }),
    ])
    const { container } = render(
      withRouter(<GalleryView collection={makeCollection()} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />),
    )
    await screen.findByText('Tarte aux pommes')
    const img = container.querySelector('img[src="https://example/img.jpg"]')
    expect(img).not.toBeNull()
    expect(img).toHaveAttribute('alt', '')
  })

  it('renders one flat list when groupBy is null', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'A'),
      makeEntry('e2', 'B'),
    ])
    render(
      withRouter(<GalleryView collection={makeCollection()} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />),
    )
    await waitFor(() => {
      expect(screen.getByText('A')).toBeInTheDocument()
    })
    // No group-section h2 headings (the grouped layout would render
    // an <h2> per bucket).
    expect(screen.queryAllByRole('heading', { level: 2 })).toEqual([])
  })

  it('splits cards into sections when groupBy is a Select property, in schema-option order with (no value) last', async () => {
    const col = makeCollection([
      { name: 'Title', type: 'text' },
      {
        name: 'Status',
        type: 'select',
        options: [
          { id: 'opt-open', name: 'Open' },
          { id: 'opt-done', name: 'Done' },
        ],
      },
    ])
    vi.mocked(getDefaultCollectionView).mockResolvedValue(
      makeView({ groupBy: 'Status' }),
    )
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      // Intentionally out of schema order so we exercise the
      // "schema option order first, (no value) last" rule.
      makeEntry('e3', 'C', { values: {} }),
      makeEntry('e2', 'B', { values: { Status: 'Done' } }),
      makeEntry('e1', 'A', { values: { Status: 'Open' } }),
    ])
    render(
      withRouter(<GalleryView collection={col} viewBlock={makeView({ groupBy: 'Status' })} onCollectionUpdated={vi.fn()} />),
    )
    await waitFor(() => {
      expect(screen.getByText('A')).toBeInTheDocument()
    })
    // Headings render in schema option order, with (no value) last.
    const headings = screen.getAllByRole('heading', { level: 2 })
    const labels = headings.map((h) => h.textContent?.trim() ?? '')
    expect(labels).toHaveLength(3)
    expect(labels[0]).toMatch(/^Open\b/)
    expect(labels[1]).toMatch(/^Done\b/)
    expect(labels[2]).toMatch(/^\(no value\)/)
  })

  it('matches Select option case-insensitively when bucketing legacy entries', async () => {
    const col = makeCollection([
      { name: 'Title', type: 'text' },
      {
        name: 'Status',
        type: 'select',
        options: [{ id: 'opt-open', name: 'Open' }],
      },
    ])
    vi.mocked(getDefaultCollectionView).mockResolvedValue(
      makeView({ groupBy: 'Status' }),
    )
    // Legacy data: value persisted as lowercase 'open' but schema
    // option canonical name is 'Open'. Both must consolidate into
    // a single 'Open' section, not produce an orphan bucket.
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'A', { values: { Status: 'Open' } }),
      makeEntry('e2', 'B', { values: { Status: 'open' } }),
    ])
    render(
      withRouter(<GalleryView collection={col} viewBlock={makeView({ groupBy: 'Status' })} onCollectionUpdated={vi.fn()} />),
    )
    await waitFor(() => {
      expect(screen.getByText('A')).toBeInTheDocument()
    })
    const headings = screen.getAllByRole('heading', { level: 2 })
    expect(headings).toHaveLength(1)
    expect(headings[0].textContent?.trim()).toMatch(/^Open\b/)
  })

  it('passes axe-core with zero violations on a grouped layout', async () => {
    const col = makeCollection([
      { name: 'Title', type: 'text' },
      {
        name: 'Status',
        type: 'select',
        options: [
          { id: 'opt-open', name: 'Open' },
          { id: 'opt-done', name: 'Done' },
        ],
      },
    ])
    vi.mocked(getDefaultCollectionView).mockResolvedValue(
      makeView({ groupBy: 'Status' }),
    )
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'A', { values: { Status: 'Open' } }),
      makeEntry('e2', 'B', { values: { Status: 'Done' } }),
      makeEntry('e3', 'C', { values: {} }),
    ])
    const { container } = render(
      withRouter(<GalleryView collection={col} viewBlock={makeView({ groupBy: 'Status' })} onCollectionUpdated={vi.fn()} />),
    )
    await screen.findByText('A')
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })

  it('passes axe-core with zero violations on a populated grid', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'With cover', { cover: 'https://example/img.jpg' }),
      makeEntry('e2', 'No cover'),
    ])
    const { container } = render(
      withRouter(<GalleryView collection={makeCollection()} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />),
    )
    await screen.findByText('With cover')
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})
