import { render, screen, waitFor } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import { MemoryRouter, Routes, Route } from 'react-router'
import { Toaster } from 'sonner'
import { DatabaseView } from './DatabaseView'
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
  updatePropertyTags: vi.fn(),
  updatePropertyOptions: vi.fn(),
  createEntry: vi.fn(),
  updateEntryValues: vi.fn(),
  listFilteredCollectionEntries: vi.fn(async () => []),
  getDefaultCollectionView: vi.fn(),
  getBlockGql: vi.fn(),
  updateViewConfig: vi.fn(),
}))

vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: vi.fn(),
}))

import { getBlockGql, getDefaultCollectionView, listFilteredCollectionEntries } from '@/lib/api'

function makeCollection(
  schema?: Array<{ name: string; type: string; options?: unknown[] }>,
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
    },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-13T00:00:00Z',
    updatedAt: '2026-04-13T00:00:00Z',
  }
}

function makeView(
  viewType: 'table' | 'kanban' | 'gallery' | 'timeline',
): Block {
  return {
    id: 'view-uuid-1',
    type: 'collection-view',
    parentId: 'collection-uuid-1',
    sortOrder: 0,
    version: 1,
    properties: { viewType },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-13T00:00:00Z',
    updatedAt: '2026-04-13T00:00:00Z',
  }
}

function withRouter(
  viewType: 'table' | 'kanban' | 'gallery' | 'timeline',
  collection: Block = makeCollection(),
) {
  vi.mocked(getBlockGql).mockResolvedValue(collection)
  vi.mocked(getDefaultCollectionView).mockResolvedValue(makeView(viewType))
  vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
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

beforeEach(() => {
  vi.mocked(getBlockGql).mockReset()
  vi.mocked(getDefaultCollectionView).mockReset()
  vi.mocked(listFilteredCollectionEntries).mockReset()
})

describe('DatabaseView dispatch (Story 2.5 review M4)', () => {
  it('renders KanbanView when stored viewType is kanban', async () => {
    render(withRouter('kanban'))
    await waitFor(() =>
      expect(screen.getByRole('region', { name: /Kanban board/i })).toBeInTheDocument(),
    )
    // TableView's `<table aria-label="Database table view">` must NOT
    // be present.
    expect(screen.queryByRole('table', { name: /Database table view/i })).toBeNull()
  })

  it('renders TableView when stored viewType is table', async () => {
    render(withRouter('table'))
    await waitFor(() =>
      expect(screen.getByRole('table', { name: /Database table view/i })).toBeInTheDocument(),
    )
    expect(screen.queryByRole('region', { name: /Kanban board/i })).toBeNull()
  })

  it('renders GalleryView when stored viewType is gallery (Story 2.7)', async () => {
    render(withRouter('gallery'))
    await waitFor(() =>
      expect(screen.getByLabelText(/Gallery of \d+ entries/i)).toBeInTheDocument(),
    )
    expect(screen.queryByRole('table', { name: /Database table view/i })).toBeNull()
    expect(screen.queryByRole('region', { name: /Kanban board/i })).toBeNull()
  })

  it('renders TimelineView when stored viewType is timeline (Story 2.8)', async () => {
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
