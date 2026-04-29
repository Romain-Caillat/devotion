import { render, screen, fireEvent, waitFor } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import axe from 'axe-core'
import { Provider as UrqlProvider, Client, fetchExchange } from 'urql'
import App from './App'
import * as api from '@/lib/api'

// Story 3.5 — capture `useNavigate` calls so we can assert the rename
// dispatch routes by block type. We re-export the rest of `react-router`
// untouched so `<BrowserRouter>` / `<Routes>` / etc. keep working.
const navigateSpy = vi.fn()
vi.mock('react-router', async () => {
  const actual = await vi.importActual<typeof import('react-router')>(
    'react-router',
  )
  return {
    ...actual,
    useNavigate: () => navigateSpy,
  }
})

// Minimal urql client for tests — subscriptions return empty by default
const testClient = new Client({
  url: '/api/graphql',
  exchanges: [fetchExchange],
})

function renderApp() {
  return render(
    <UrqlProvider value={testClient}>
      <App />
    </UrqlProvider>,
  )
}

// Mock the API module
vi.mock('@/lib/api', () => ({
  listPageTree: vi.fn().mockResolvedValue([]),
  createPage: vi.fn().mockResolvedValue({
    id: 'test-uuid-1',
    type: 'page',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: 'Untitled' },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-11T00:00:00Z',
    updatedAt: '2026-04-11T00:00:00Z',
  }),
  createDatabase: vi.fn().mockResolvedValue({
    id: 'test-collection-1',
    type: 'collection',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { schema: [{ name: 'Title', type: 'text' }] },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-13T00:00:00Z',
    updatedAt: '2026-04-13T00:00:00Z',
  }),
  createDashboard: vi.fn().mockResolvedValue({
    id: 'test-dashboard-1',
    type: 'dashboard',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: 'Untitled dashboard', layout: [] },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-28T00:00:00Z',
    updatedAt: '2026-04-28T00:00:00Z',
  }),
  duplicatePage: vi.fn(),
  movePage: vi.fn(),
  deleteBlock: vi.fn(),
  addProperty: vi.fn(),
  getPage: vi.fn().mockResolvedValue({
    id: 'test-uuid-1',
    type: 'page',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: 'Test Page' },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-11T00:00:00Z',
    updatedAt: '2026-04-11T00:00:00Z',
  }),
  updateBlock: vi.fn().mockResolvedValue({
    id: 'test-uuid-1',
    type: 'page',
    parentId: null,
    sortOrder: 0,
    version: 2,
    properties: { title: 'Updated' },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-11T00:00:00Z',
    updatedAt: '2026-04-11T00:00:00Z',
  }),
  // Story 3.6 — `<DashboardView>` (mounted by `<WallView>` for the
  // /wall/:id test) calls these in addition to the page-tree set.
  // The rest of the test suite only navigates `/`, so these are
  // unused there. `getPage` is already defined above (line ~85) for
  // page navigation; we override it inside the wall test via
  // `vi.mocked(api.getPage).mockResolvedValue(...)`.
  getBlocksByIds: vi.fn().mockResolvedValue([]),
  patchLayout: vi.fn(),
  addWidget: vi.fn(),
  patchWidget: vi.fn(),
  removeWidget: vi.fn(),
  listFilteredCollectionEntries: vi.fn().mockResolvedValue([]),
  createEntry: vi.fn(),
  getBlockGql: vi.fn().mockResolvedValue(null),
  ApiError: class ApiError extends Error {
    code: string
    constructor(message: string, code = 'VALIDATION_ERROR') {
      super(message)
      this.code = code
      this.name = 'ApiError'
    }
  },
}))

describe('App', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    navigateSpy.mockClear()
  })

  it('renders empty state when no pages', async () => {
    renderApp()
    expect(await screen.findByText('Nothing here yet')).toBeInTheDocument()
  })

  it('shows both create page and create database CTAs in empty state', async () => {
    renderApp()
    expect(await screen.findByText('Create your first page')).toBeInTheDocument()
    expect(screen.getByText('Create your first database')).toBeInTheDocument()
  })

  it('renders sidebar with Pages heading', async () => {
    renderApp()
    expect(await screen.findByText('Pages')).toBeInTheDocument()
  })

  it('has create-new dropdown trigger in sidebar', async () => {
    renderApp()
    expect(
      await screen.findByRole('button', { name: 'Create new' }),
    ).toBeInTheDocument()
  })

  it('opens dropdown with new page, new database, and new dashboard options', async () => {
    renderApp()
    const trigger = await screen.findByRole('button', { name: 'Create new' })
    fireEvent.click(trigger)
    expect(await screen.findByText('New page')).toBeInTheDocument()
    expect(screen.getByText('New database')).toBeInTheDocument()
    // Story 3.1
    expect(screen.getByText('New dashboard')).toBeInTheDocument()
  })

  it('shows the dashboard CTA in the empty state (Story 3.1)', async () => {
    renderApp()
    expect(await screen.findByText('Create your first page')).toBeInTheDocument()
    expect(screen.getByText('Create your first database')).toBeInTheDocument()
    expect(screen.getByText('Create your first dashboard')).toBeInTheDocument()
  })

  it('passes axe-core accessibility check', async () => {
    const { container } = renderApp()
    // Wait for async state to settle
    await screen.findByText('Pages')
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })

  // Story 3.5 — `handleRenamePage` dispatches by block type. Pre-3.5
  // the handler hard-coded `/page/${id}` which 404s the route guard for
  // dashboards (and was a latent bug for collections). These tests
  // gate the dispatch via the actual sidebar context-menu surface.

  it('Rename a dashboard from the sidebar navigates to /dashboard/{id} with focusTitle=true (Story 3.5)', async () => {
    vi.mocked(api.listPageTree).mockResolvedValueOnce([
      {
        id: 'd-rename',
        type: 'dashboard',
        parentId: null,
        sortOrder: 0,
        version: 1,
        properties: { title: 'Daily', layout: [] },
        encryptionTier: 4,
        alive: true,
        createdBy: null,
        updatedBy: null,
        createdAt: '2026-04-29T00:00:00Z',
        updatedAt: '2026-04-29T00:00:00Z',
      } as never,
    ])

    renderApp()
    const row = await screen.findByRole('button', { name: /daily/i })
    fireEvent.contextMenu(row)
    fireEvent.click(await screen.findByRole('menuitem', { name: /^rename$/i }))

    await waitFor(() => {
      expect(navigateSpy).toHaveBeenCalledWith('/dashboard/d-rename', {
        state: { focusTitle: true },
      })
    })
  })

  it('Rename a collection from the sidebar navigates to /database/{id} with focusTitle=true (Story 3.5 — latent bug regression)', async () => {
    vi.mocked(api.listPageTree).mockResolvedValueOnce([
      {
        id: 'c-rename',
        type: 'collection',
        parentId: null,
        sortOrder: 0,
        version: 1,
        properties: { title: 'My DB', schema: [{ name: 'Title', type: 'text' }] },
        encryptionTier: 4,
        alive: true,
        createdBy: null,
        updatedBy: null,
        createdAt: '2026-04-29T00:00:00Z',
        updatedAt: '2026-04-29T00:00:00Z',
      } as never,
    ])

    renderApp()
    // Collections live in the page tree, not a SidebarSection.
    const row = await screen.findByRole('button', { name: /my db/i })
    fireEvent.contextMenu(row)
    fireEvent.click(await screen.findByRole('menuitem', { name: /^rename$/i }))

    await waitFor(() => {
      expect(navigateSpy).toHaveBeenCalledWith('/database/c-rename', {
        state: { focusTitle: true },
      })
    })
  })

  it('Rename a page from the sidebar navigates to /page/{id} with focusTitle=true (Story 3.5 — Story 1.x regression)', async () => {
    vi.mocked(api.listPageTree).mockResolvedValueOnce([
      {
        id: 'p-rename',
        type: 'page',
        parentId: null,
        sortOrder: 0,
        version: 1,
        properties: { title: 'My page' },
        encryptionTier: 4,
        alive: true,
        createdBy: null,
        updatedBy: null,
        createdAt: '2026-04-29T00:00:00Z',
        updatedAt: '2026-04-29T00:00:00Z',
      } as never,
    ])

    renderApp()
    const row = await screen.findByRole('button', { name: /my page/i })
    fireEvent.contextMenu(row)
    fireEvent.click(await screen.findByRole('menuitem', { name: /^rename$/i }))

    await waitFor(() => {
      expect(navigateSpy).toHaveBeenCalledWith('/page/p-rename', {
        state: { focusTitle: true },
      })
    })
  })

  // Story 3.6 — `/wall/:id` is registered as a sibling of the catch-all
  // `/*` route, so it bypasses `<Layout>`'s sidebar / search palette /
  // Cmd+/+K plumbing. The test pushes the wall URL into history,
  // mounts <App />, and asserts the chromeless wall surface renders.
  it('renders <WallView> at /wall/:id and bypasses <Layout> (Story 3.6)', async () => {
    vi.mocked(api.listPageTree).mockResolvedValue([
      {
        id: 'wall-dash',
        type: 'dashboard',
        parentId: null,
        sortOrder: 0,
        version: 1,
        properties: { title: 'Kitchen', layout: [] },
        encryptionTier: 4,
        alive: true,
        createdBy: null,
        updatedBy: null,
        createdAt: '2026-04-29T00:00:00Z',
        updatedAt: '2026-04-29T00:00:00Z',
      } as never,
    ])
    vi.mocked(api.getPage).mockResolvedValue({
      id: 'wall-dash',
      type: 'dashboard',
      parentId: null,
      sortOrder: 0,
      version: 1,
      properties: { title: 'Kitchen', layout: [] },
      encryptionTier: 4,
      alive: true,
      createdBy: null,
      updatedBy: null,
      createdAt: '2026-04-29T00:00:00Z',
      updatedAt: '2026-04-29T00:00:00Z',
    } as never)

    const originalPath = window.location.pathname
    window.history.pushState({}, '', '/wall/wall-dash')
    try {
      renderApp()

      // Static <h1> for the title (wall mode rendering). Lazy
      // chunk + getPage RTT can take a few ticks under jsdom; bump
      // the waitFor timeout to 5 s to absorb the variance.
      await waitFor(
        () => {
          expect(
            screen.getByRole('heading', { level: 1, name: /kitchen/i }),
          ).toBeInTheDocument()
        },
        { timeout: 5000 },
      )
      // No <Sidebar> chrome — the "Pages" heading is owned by
      // `<Layout>`, which never mounts on /wall/:id.
      expect(screen.queryByText(/^pages$/i)).not.toBeInTheDocument()
      // The wall class is mounted on <html>.
      expect(document.documentElement.classList.contains('wall')).toBe(true)
    } finally {
      window.history.pushState({}, '', originalPath)
      document.documentElement.classList.remove('wall')
    }
  })
})
