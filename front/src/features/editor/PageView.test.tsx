import { render, screen, fireEvent, act, waitFor } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import { MemoryRouter, Route, Routes } from 'react-router'
import { PageView } from './PageView'

const mockGetPage = vi.fn()
const mockUpdateBlock = vi.fn()
const mockCreateDatabase = vi.fn()

vi.mock('@/lib/api', () => ({
  getPage: (...args: unknown[]) => mockGetPage(...args),
  updateBlock: (...args: unknown[]) => mockUpdateBlock(...args),
  createDatabase: (...args: unknown[]) => mockCreateDatabase(...args),
  // Story 4.3 — `<PageView>` now mounts `<ShareDialog>` and calls
  // `useEffectiveRole`. Default to 'none' so the Share button stays
  // hidden across these tests.
  getEffectiveRoleOnBlock: vi.fn().mockResolvedValue('none'),
  listPermissionsByObjectGql: vi.fn().mockResolvedValue([]),
  listUsers: vi.fn().mockResolvedValue([]),
}))

const testPage = {
  id: 'test-uuid-1',
  type: 'page',
  parentId: null,
  sortOrder: 0,
  version: 1,
  properties: {
    title: 'My Test Page',
    content: [{ type: 'p', children: [{ text: 'Hello world' }] }],
  },
  encryptionTier: 4,
  alive: true,
  createdBy: null,
  updatedBy: null,
  createdAt: '2026-04-11T00:00:00Z',
  updatedAt: '2026-04-11T00:00:00Z',
}

function renderPageView(pageId = 'test-uuid-1') {
  const onPageUpdated = vi.fn()
  const onPageCreated = vi.fn()
  const result = render(
    <MemoryRouter initialEntries={[`/page/${pageId}`]}>
      <Routes>
        <Route
          path="page/:id"
          element={<PageView onPageUpdated={onPageUpdated} onPageCreated={onPageCreated} />}
        />
      </Routes>
    </MemoryRouter>,
  )
  return { ...result, onPageUpdated, onPageCreated }
}

describe('PageView', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mockGetPage.mockResolvedValue(testPage)
    mockUpdateBlock.mockResolvedValue({ ...testPage, version: 2, properties: { title: 'Updated' } })
  })

  it('renders page title', async () => {
    renderPageView()
    expect(await screen.findByDisplayValue('My Test Page')).toBeInTheDocument()
  })

  it('spans the full width by default and caps the column when pageWidth is normal', async () => {
    const { unmount } = renderPageView()
    const title = await screen.findByDisplayValue('My Test Page')
    expect(title.closest('.max-w-\\[720px\\]')).toBeNull()
    unmount()

    mockGetPage.mockResolvedValue({
      ...testPage,
      properties: { ...testPage.properties, pageWidth: 'normal' },
    })
    renderPageView()
    const narrow = await screen.findByDisplayValue('My Test Page')
    expect(narrow.closest('.max-w-\\[720px\\]')).not.toBeNull()
  })

  it('shows skeleton while loading', () => {
    mockGetPage.mockReturnValue(new Promise(() => {}))
    renderPageView()
    expect(document.querySelector('.animate-pulse')).toBeTruthy()
  })

  it('auto-saves title after debounce', async () => {
    const { onPageUpdated } = renderPageView()
    const input = await screen.findByDisplayValue('My Test Page')

    await act(async () => {
      fireEvent.change(input, { target: { value: 'New Title' } })
    })

    expect(mockUpdateBlock).not.toHaveBeenCalled()

    await waitFor(
      () => {
        expect(mockUpdateBlock).toHaveBeenCalledWith('test-uuid-1', { title: 'New Title' })
      },
      { timeout: 2000 },
    )

    await waitFor(() => {
      expect(onPageUpdated).toHaveBeenCalled()
    })
  })

  // editor/never-lose-a-pending-edit — leaving within the debounce
  // window used to drop the rename.
  it('sends a pending title as soon as the page is left', async () => {
    const { unmount } = renderPageView()
    const input = await screen.findByDisplayValue('My Test Page')
    fireEvent.change(input, { target: { value: 'Renamed' } })
    expect(mockUpdateBlock).not.toHaveBeenCalled()
    unmount()
    await waitFor(() => {
      expect(mockUpdateBlock).toHaveBeenCalledWith('test-uuid-1', { title: 'Renamed' })
    })
  })

  it('shows error when page load fails', async () => {
    mockGetPage.mockRejectedValue(new Error('Network error'))
    renderPageView()
    expect(await screen.findByText('Network error')).toBeInTheDocument()
  })

  it('mounts Plate editor after page loads', async () => {
    renderPageView()
    await screen.findByDisplayValue('My Test Page')
    await waitFor(() => {
      expect(document.querySelector('[data-slate-editor]')).toBeTruthy()
    })
  })

  // Story 4.3 — Share trigger visibility gate.
  it('shows Share button when caller is admin or above', async () => {
    const api = (await import('@/lib/api')) as unknown as {
      getEffectiveRoleOnBlock: { mockResolvedValueOnce: (v: unknown) => void }
    }
    api.getEffectiveRoleOnBlock.mockResolvedValueOnce('admin')
    renderPageView()
    await waitFor(() => {
      expect(screen.queryByTestId('page-share-trigger')).toBeInTheDocument()
    })
  })

  it('hides Share button when caller has no admin role', async () => {
    renderPageView()
    await screen.findByDisplayValue('My Test Page')
    expect(screen.queryByTestId('page-share-trigger')).not.toBeInTheDocument()
  })

  // databases/nest-in-pages
  it('devotion:create-database creates the collection with the page as parent, inserts a marker, and notifies the sidebar', async () => {
    const createdCollection = {
      id: 'collection-1',
      type: 'collection',
      parentId: 'test-uuid-1',
      sortOrder: 0,
      version: 1,
      properties: {},
      encryptionTier: 4,
      alive: true,
      createdBy: null,
      updatedBy: null,
      createdAt: '2026-04-11T00:00:00Z',
      updatedAt: '2026-04-11T00:00:00Z',
    }
    mockCreateDatabase.mockResolvedValue(createdCollection)
    const { onPageCreated } = renderPageView()
    await screen.findByDisplayValue('My Test Page')

    const insertNodes = vi.fn()

    await act(async () => {
      window.dispatchEvent(
        new CustomEvent('devotion:create-database', {
          detail: { editor: { tf: { insertNodes } } },
        }),
      )
    })

    await waitFor(() => {
      expect(mockCreateDatabase).toHaveBeenCalledWith('test-uuid-1')
    })
    expect(insertNodes).toHaveBeenCalledWith(
      { type: 'database_view', collectionId: 'collection-1', children: [{ text: '' }] },
      { select: true },
    )
    expect(onPageCreated).toHaveBeenCalledWith(createdCollection)
  })
})
