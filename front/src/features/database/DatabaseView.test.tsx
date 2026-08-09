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
  getOrCreateCollectionViewByViewType: vi.fn(),
  setActiveViewType: vi.fn(),
  getBlockGql: vi.fn(),
  updateViewConfig: vi.fn(),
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
  getBlockGql,
  getOrCreateCollectionViewByViewType,
  listFilteredCollectionEntries,
  setActiveViewType,
} from '@/lib/api'

function makeCollection(
  schema?: Array<{ name: string; type: string; options?: unknown[] }>,
  activeViewType?: 'table' | 'kanban' | 'calendar' | 'gallery' | 'timeline',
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
      // Story 2.9 — `activeViewType` drives the parent's dispatch.
      // Tests that don't pass this default to a missing key (which
      // clamps to 'table' via parseActiveViewType).
      ...(activeViewType ? { activeViewType } : {}),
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
  viewType: 'table' | 'kanban' | 'calendar' | 'gallery' | 'timeline',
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
  viewType: 'table' | 'kanban' | 'calendar' | 'gallery' | 'timeline',
  collection?: Block,
) {
  // Story 2.9 — the parent dispatches off `properties.activeViewType`,
  // not off the view block's `viewType`. Inject the active key so the
  // test exercises the full parent → child path. If the caller passed
  // a custom collection (e.g. a custom schema), splice the active key
  // onto it so the dispatch still picks `viewType`.
  const collectionForTest: Block = collection
    ? {
        ...collection,
        properties: {
          ...collection.properties,
          activeViewType: viewType,
        },
      }
    : makeCollection(undefined, viewType)
  vi.mocked(getBlockGql).mockResolvedValue(collectionForTest)
  vi.mocked(getOrCreateCollectionViewByViewType).mockResolvedValue(makeView(viewType))
  vi.mocked(setActiveViewType).mockResolvedValue(collectionForTest)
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
  vi.mocked(getOrCreateCollectionViewByViewType).mockReset()
  vi.mocked(setActiveViewType).mockReset()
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
