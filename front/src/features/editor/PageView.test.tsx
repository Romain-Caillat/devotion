import { render, screen, fireEvent, act, waitFor } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import { MemoryRouter, Route, Routes } from 'react-router'
import type { Value } from 'platejs'
import { createPlateEditor } from 'platejs/react'
import { PageView } from './PageView'
import { DatabaseViewPlugin } from '@/components/editor/plugins/database-view-kit'
import { LinkedViewPlugin } from '@/components/editor/plugins/linked-view-kit'

/** A headless editor with the caret at the end of its last line. */
function slashEditor(value: Value) {
  const editor = createPlateEditor({ plugins: [DatabaseViewPlugin, LinkedViewPlugin], value })
  editor.tf.select(editor.api.end([value.length - 1])!)
  return editor
}

const mockGetPage = vi.fn()
const mockUpdateBlock = vi.fn()
const mockCreateDatabase = vi.fn()

vi.mock('@/lib/api', () => ({
  // apiErrorMessage checks `instanceof ApiError`.
  ApiError: class ApiError extends Error {},
  getPage: (...args: unknown[]) => mockGetPage(...args),
  updateBlock: (...args: unknown[]) => mockUpdateBlock(...args),
  // platform/work-offline — titles go out with their base.
  replayTitle: async (id: string, title: string) => ({ data: await mockUpdateBlock(id, { title }), superseded: [] }),
  createDatabase: (...args: unknown[]) => mockCreateDatabase(...args),
  // Story 4.3 — `<PageView>` now mounts `<ShareDialog>` and calls
  // `useEffectiveRole`. Default to 'none' so the Share button stays
  // hidden across these tests.
  getEffectiveRoleOnBlock: vi.fn().mockResolvedValue('none'),
  listPermissionsByObjectGql: vi.fn().mockResolvedValue([]),
  listUsers: vi.fn().mockResolvedValue([]),
  listPageHistory: (...args: unknown[]) => mockListPageHistory(...args),
  getPageRevision: (...args: unknown[]) => mockGetPageRevision(...args),
}))

const mockListPageHistory = vi.fn()
const mockGetPageRevision = vi.fn()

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
    // The raw (English, technical) failure is not shown: the reader
    // gets a translated message instead.
    mockGetPage.mockRejectedValue(new Error('Network error'))
    renderPageView()
    expect(await screen.findByText('Failed to load page')).toBeInTheDocument()
  })

  it('names the browser tab after the page, live while its title is typed', async () => {
    renderPageView()
    const input = await screen.findByDisplayValue('My Test Page')
    expect(document.title).toBe('My Test Page · Devotion')
    fireEvent.change(input, { target: { value: 'Renamed' } })
    expect(document.title).toBe('Renamed · Devotion')
    // An emptied title reads as the placeholder the field shows.
    fireEvent.change(input, { target: { value: '' } })
    expect(document.title).toBe('Untitled · Devotion')
  })

  it("shows the page's emoji as the tab icon", async () => {
    mockGetPage.mockResolvedValue({ ...testPage, properties: { ...testPage.properties, icon: '🌱' } })
    renderPageView()
    await screen.findByDisplayValue('My Test Page')
    const icon = document.head.querySelector<HTMLLinkElement>('link[rel="icon"]')
    expect(icon?.href).toContain(encodeURIComponent('🌱'))
  })

  it('keeps the tab generic for a page that cannot open', async () => {
    document.title = 'Somewhere else · Devotion'
    mockGetPage.mockRejectedValue(new Error('Network error'))
    renderPageView()
    await screen.findByText('Failed to load page')
    expect(document.title).toBe('Devotion')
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

  // editor/restore-page-history — the restored body is saved through the
  // ordinary save path, title included.
  it('restores an earlier version by saving its title and body', async () => {
    const api = (await import('@/lib/api')) as unknown as {
      getEffectiveRoleOnBlock: { mockResolvedValue: (v: unknown) => void }
    }
    api.getEffectiveRoleOnBlock.mockResolvedValue('editor')
    const oldContent = [{ type: 'p', children: [{ text: 'The paragraph I deleted' }] }]
    const summary = (id: string, title: string) => ({
      id,
      authors: [{ id: 'u1', email: 'me@home' }],
      title,
      createdAt: '2026-09-24T10:00:00Z',
      updatedAt: '2026-09-24T10:05:00Z',
    })
    mockListPageHistory.mockResolvedValue([summary('rev-now', 'My Test Page'), summary('rev-old', 'Yesterday')])
    mockGetPageRevision.mockImplementation(async (_page: string, rev: string) => ({
      id: rev,
      authors: ['u1'],
      createdAt: '2026-09-24T10:00:00Z',
      updatedAt: '2026-09-24T10:05:00Z',
      properties:
        rev === 'rev-old'
          ? { title: 'Yesterday', content: oldContent }
          : testPage.properties,
      previousProperties: null,
    }))

    renderPageView()
    await screen.findByDisplayValue('My Test Page')
    fireEvent.click(screen.getByRole('button', { name: /page menu/i }))
    fireEvent.click(await screen.findByRole('menuitem', { name: /page history/i }))
    const versions = await screen.findAllByRole('button', { name: /me@home/ })
    fireEvent.click(versions[1])
    expect(await screen.findByText('The paragraph I deleted')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: /restore this version/i }))

    await waitFor(() => {
      // Sent with the body it replaces, so the server merges it in.
      expect(mockUpdateBlock).toHaveBeenCalledWith(
        'test-uuid-1',
        { content: oldContent },
        { base: { content: expect.any(Array) } },
      )
    })
    await waitFor(
      () => expect(mockUpdateBlock).toHaveBeenCalledWith('test-uuid-1', { title: 'Yesterday' }),
      { timeout: 2000 },
    )
    api.getEffectiveRoleOnBlock.mockResolvedValue('none')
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
      alive: true,
      createdBy: null,
      updatedBy: null,
      createdAt: '2026-04-11T00:00:00Z',
      updatedAt: '2026-04-11T00:00:00Z',
    }
    mockCreateDatabase.mockResolvedValue(createdCollection)
    const { onPageCreated } = renderPageView()
    await screen.findByDisplayValue('My Test Page')

    // The slash menu leaves the caret on the (now empty) line it was
    // typed in, below some text.
    const editor = slashEditor([
      { type: 'p', children: [{ text: 'Intro' }] },
      { type: 'p', children: [{ text: '' }] },
    ])

    await act(async () => {
      window.dispatchEvent(
        new CustomEvent('devotion:create-database', { detail: { editor } }),
      )
    })

    await waitFor(() => {
      expect(mockCreateDatabase).toHaveBeenCalledWith('test-uuid-1')
    })
    // The marker takes the place of the empty line — no stray blank
    // line left above the database (debug report: "a line break I
    // cannot delete").
    await waitFor(() => expect(editor.children[1]).toMatchObject({ type: 'database_view', collectionId: 'collection-1' }))
    expect(editor.children).toHaveLength(2)
    expect(editor.children[0]).toMatchObject({ children: [{ text: 'Intro' }] })
    expect(onPageCreated).toHaveBeenCalledWith(createdCollection)
  })
  // editor/embed-editable-pages
  it('a database made from an embedded page belongs to that page, not the one open', async () => {
    mockCreateDatabase.mockResolvedValue({ id: 'collection-2', type: 'collection', properties: {} })
    renderPageView()
    await screen.findByDisplayValue('My Test Page')
    // The editor of the embedded page answers with its own page.
    const embeddedEditor = slashEditor([{ type: 'p', children: [{ text: '' }] }])
    embeddedEditor.setOption(LinkedViewPlugin, 'hostPageId', 'embedded-page')
    await act(async () => {
      window.dispatchEvent(
        new CustomEvent('devotion:create-database', { detail: { editor: embeddedEditor } }),
      )
    })
    await waitFor(() => expect(mockCreateDatabase).toHaveBeenCalledWith('embedded-page'))
    await waitFor(() => expect(embeddedEditor.children[0]).toMatchObject({ type: 'database_view', collectionId: 'collection-2' }))
  })
})
