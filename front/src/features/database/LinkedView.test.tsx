import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import { MemoryRouter } from 'react-router'
import { DatabaseView } from './DatabaseView'
import type { Block } from '@/lib/types'

// databases/embed-linked-views — a database shown in another page:
// one view, its own settings (the page's editors), the source's entries
// and columns (the source's editors), nothing at all for a reader who
// may not read the source.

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
  getLinkedView: vi.fn(),
  updateLinkedViewConfig: vi.fn(),
  setActiveView: vi.fn(),
  createView: vi.fn(),
  renameView: vi.fn(),
  duplicateView: vi.fn(),
  deleteView: vi.fn(),
  reorderViews: vi.fn(),
  getBlockGql: vi.fn(),
  updateViewConfig: vi.fn(),
  getEffectiveRoleOnBlock: vi.fn().mockResolvedValue('none'),
  listPermissionsByObjectGql: vi.fn().mockResolvedValue([]),
  listUsers: vi.fn().mockResolvedValue([]),
}))

vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: vi.fn(),
}))

const { toastMock } = vi.hoisted(() => {
  const toastMock = Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn() })
  return { toastMock }
})
vi.mock('sonner', () => ({ toast: toastMock, Toaster: () => null }))

import {
  createEntry,
  getEffectiveRoleOnBlock,
  getLinkedView,
  listFilteredCollectionEntries,
  updateLinkedViewConfig,
  updateViewConfig,
} from '@/lib/api'

const base = {
  sortOrder: 0,
  version: 1,
  encryptionTier: 4,
  alive: true,
  createdBy: null,
  updatedBy: null,
  createdAt: '2026-09-27T00:00:00Z',
  updatedAt: '2026-09-27T00:00:00Z',
}

const source: Block = {
  ...base,
  id: 'tasks',
  type: 'collection',
  parentId: null,
  properties: {
    title: 'Tasks',
    schema: [
      { name: 'Title', type: 'text' },
      { name: 'Project', type: 'text' },
    ],
  },
}

const linkedView: Block = {
  ...base,
  id: 'lv-1',
  type: 'linked-view',
  parentId: 'house-page',
  properties: {
    sourceCollectionId: 'tasks',
    viewType: 'table',
    filters: [{ property: 'Project', operator: 'equals', value: 'House' }],
  },
}

/** Role on the linked view (= the page) and on the source. */
function roles(page: string, db: string) {
  vi.mocked(getEffectiveRoleOnBlock).mockImplementation(async (id: string) =>
    (id === 'lv-1' ? page : db) as never,
  )
}

function renderLinked() {
  return render(
    <MemoryRouter>
      <DatabaseView linkedViewId="lv-1" embedded notFoundFallback={<div data-testid="absent" />} />
    </MemoryRouter>,
  )
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(getLinkedView).mockResolvedValue({ view: linkedView, source })
  vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
})

describe('linked view', () => {
  it('shows nothing at all to a reader who may not read the source', async () => {
    vi.mocked(getLinkedView).mockRejectedValue(new ApiError('Block not found', 'NOT_FOUND'))
    renderLinked()
    expect(await screen.findByTestId('absent')).toBeInTheDocument()
    expect(screen.queryByText('Tasks')).toBeNull()
    expect(toastMock.error).not.toHaveBeenCalled()
  })

  it("shows the source's title as a link to it, one view and no tab strip", async () => {
    roles('editor', 'editor')
    const opened = vi.fn()
    window.addEventListener('devotion:navigate-page', opened)
    renderLinked()
    const title = await screen.findByRole('button', { name: 'Open the database “Tasks”' })
    expect(screen.queryByRole('tablist')).toBeNull()
    fireEvent.click(title)
    expect((opened.mock.calls[0][0] as CustomEvent).detail).toEqual({ pageId: 'tasks', kind: 'database' })
    window.removeEventListener('devotion:navigate-page', opened)
    // Entries come from the source, filtered by the linked view's settings.
    await waitFor(() =>
      expect(listFilteredCollectionEntries).toHaveBeenCalledWith(
        'tasks',
        expect.objectContaining({ filters: linkedView.properties.filters }),
      ),
    )
  })

  it('lets an editor of the page who only reads the source change the filtering, not the entries', async () => {
    roles('editor', 'viewer')
    vi.mocked(updateLinkedViewConfig).mockResolvedValue(linkedView)
    renderLinked()
    const chip = await screen.findByRole('button', { name: /Remove filter: Project/ })
    expect(screen.queryByRole('button', { name: 'Create new entry' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Add property' })).toBeNull()
    fireEvent.click(chip)
    await waitFor(() =>
      expect(updateLinkedViewConfig).toHaveBeenCalledWith('lv-1', expect.objectContaining({ filters: [] })),
    )
    expect(updateViewConfig).not.toHaveBeenCalled()
  })

  it('lets a reader of the page who edits the source add entries, not change the filtering', async () => {
    roles('viewer', 'editor')
    renderLinked()
    expect(await screen.findByRole('button', { name: 'Create new entry' })).toBeInTheDocument()
    expect(screen.getByRole('region', { name: 'Active filters' })).toHaveTextContent('House')
    expect(screen.queryByRole('button', { name: /Remove filter/ })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Filter' })).toBeNull()
  })

  it('says where a new entry went when the filters hide it, and passes the view', async () => {
    roles('editor', 'editor')
    const created: Block = { ...base, id: 'new-entry', type: 'page', parentId: 'tasks', properties: { title: 'Paint' } }
    vi.mocked(createEntry).mockResolvedValue(created)
    renderLinked()
    fireEvent.click(await screen.findByRole('button', { name: 'Create new entry' }))
    const title = await screen.findByRole('textbox', { name: /Title/i })
    fireEvent.change(title, { target: { value: 'Paint' } })
    fireEvent.keyDown(title, { key: 'Enter' })
    await waitFor(() => expect(createEntry).toHaveBeenCalledWith('tasks', expect.anything(), 'lv-1'))
    await waitFor(() =>
      expect(toastMock).toHaveBeenCalledWith(
        'Created in “Tasks”, hidden by this view\'s filters',
        expect.objectContaining({ action: expect.objectContaining({ label: 'Open' }) }),
      ),
    )
  })

  it('stays quiet when the new entry shows in the view', async () => {
    roles('editor', 'editor')
    const created: Block = { ...base, id: 'new-entry', type: 'page', parentId: 'tasks', properties: { title: 'Paint' } }
    vi.mocked(createEntry).mockResolvedValue(created)
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([created])
    renderLinked()
    fireEvent.click(await screen.findByRole('button', { name: 'Create new entry' }))
    const title = await screen.findByRole('textbox', { name: /Title/i })
    fireEvent.change(title, { target: { value: 'Paint' } })
    fireEvent.keyDown(title, { key: 'Enter' })
    await waitFor(() => expect(createEntry).toHaveBeenCalled())
    await new Promise((r) => setTimeout(r, 50))
    expect(toastMock).not.toHaveBeenCalledWith(expect.stringContaining('hidden'), expect.anything())
  })
})
