import { render, screen, fireEvent, waitFor } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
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

// Story 4.1 — mock the auth context so existing tests (which expect an
// authenticated user landing on `/`) keep passing. Individual tests
// can mutate `mockAuthState` to flip the user to `null` and exercise
// the unauthenticated path.
const mockAuthState = {
  user: { id: 'test-user', email: 'test@example.com' } as
    | { id: string; email: string }
    | null,
  isAuthenticating: false,
  isAuthenticated: true,
  error: null as string | null,
  login: vi.fn(),
  logout: vi.fn(),
}
vi.mock('@/lib/auth', () => ({
  useAuth: () => mockAuthState,
  AuthProvider: ({ children }: { children: React.ReactNode }) => <>{children}</>,
  AUTH_REDIRECT_EVENT: 'auth-redirect-to-login',
}))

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
  // `dashboards/set-home-screen` — `/` redirects to the home dashboard,
  // so any test seeding a dashboard now mounts `<DashboardView>`.
  getEffectiveRoleOnBlock: vi.fn().mockResolvedValue('owner'),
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
    // Default state: authenticated user (existing tests assume this).
    mockAuthState.user = { id: 'test-user', email: 'test@example.com' }
    mockAuthState.isAuthenticating = false
    mockAuthState.isAuthenticated = true
    mockAuthState.error = null
  })

  // `dashboards/set-home-screen` — `/` now redirects (for real, through
  // react-router's own `<Navigate>`, not the spied hook) to the home
  // dashboard. Reset the URL so one test's redirect never leaks into
  // the next test's starting route.
  afterEach(() => {
    window.history.pushState({}, '', '/')
  })

  const homeFixture = (id: string, type: 'page' | 'dashboard', title: string) =>
    ({
      id,
      type,
      parentId: null,
      sortOrder: 0,
      version: 1,
      properties: type === 'dashboard' ? { title, layout: [] } : { title },
      encryptionTier: 4,
      alive: true,
      createdBy: null,
      updatedBy: null,
      createdAt: '2026-09-25T00:00:00Z',
      updatedAt: '2026-09-25T00:00:00Z',
    }) as never

  it('opens on the first dashboard of the sidebar (dashboards/set-home-screen)', async () => {
    vi.mocked(api.listPageTree).mockResolvedValueOnce([
      homeFixture('p-1', 'page', 'Notes'),
      homeFixture('d-home', 'dashboard', 'Overview'),
      homeFixture('d-other', 'dashboard', 'Kitchen'),
    ])
    renderApp()
    await waitFor(() => {
      expect(window.location.pathname).toBe('/dashboard/d-home')
    })
    // The sidebar marks Home as the current screen, and Home targets
    // the home dashboard directly.
    const home = screen.getAllByRole('button', { name: 'Home' })[0]
    expect(home).toHaveAttribute('aria-current', 'page')
    fireEvent.click(home)
    expect(navigateSpy).toHaveBeenCalledWith('/dashboard/d-home')
  })

  it("opens on the viewer's own dashboard before a shared one (dashboards/set-home-screen)", async () => {
    vi.mocked(api.listPageTree).mockResolvedValueOnce([
      { ...(homeFixture('d-shared', 'dashboard', 'Family') as object), createdBy: 'other-user' } as never,
      { ...(homeFixture('d-mine', 'dashboard', 'Mine') as object), createdBy: 'test-user' } as never,
    ])
    renderApp()
    await waitFor(() => {
      expect(window.location.pathname).toBe('/dashboard/d-mine')
    })
  })

  it('offers a home dashboard when content exists but no dashboard (dashboards/set-home-screen)', async () => {
    vi.mocked(api.listPageTree).mockResolvedValueOnce([
      homeFixture('p-1', 'page', 'Notes'),
    ])
    renderApp()
    fireEvent.click(
      await screen.findByRole('button', { name: 'Create your home dashboard' }),
    )
    // The new dashboard joins the tree, so it becomes home and `/`
    // lands on it.
    await waitFor(() => {
      expect(window.location.pathname).toBe('/dashboard/test-dashboard-1')
    })
  })

  it('does not flash the first-run screen while the tree is loading (dashboards/set-home-screen)', async () => {
    let resolveTree: (v: never[]) => void = () => {}
    vi.mocked(api.listPageTree).mockReturnValueOnce(
      new Promise((r) => {
        resolveTree = r
      }),
    )
    renderApp()
    await screen.findByText('Pages', { selector: 'span.text-sm' })
    expect(screen.queryByText('Nothing here yet')).not.toBeInTheDocument()
    resolveTree([homeFixture('d-home', 'dashboard', 'Overview')])
    await waitFor(() => {
      expect(window.location.pathname).toBe('/dashboard/d-home')
    })
    expect(screen.queryByText('Nothing here yet')).not.toBeInTheDocument()
  })

  it('the sidebar Home row goes back home in one click (dashboards/set-home-screen)', async () => {
    renderApp()
    fireEvent.click((await screen.findAllByRole('button', { name: 'Home' }))[0])
    expect(navigateSpy).toHaveBeenCalledWith('/')
  })

  it('keeps home one click away with the sidebar collapsed (dashboards/set-home-screen)', async () => {
    renderApp()
    fireEvent.click(await screen.findByRole('button', { name: 'Toggle sidebar' }))
    const floating = await screen.findByRole('button', { name: 'Open sidebar' })
    const home = floating.parentElement!.querySelector('button[aria-label="Home"]')
    expect(home).not.toBeNull()
    fireEvent.click(home!)
    expect(navigateSpy).toHaveBeenCalledWith('/')
  })

  it('mobile navigation has Dashboard as its first tab (dashboards/set-home-screen)', async () => {
    renderApp()
    const nav = await screen.findByRole('navigation', { name: 'Mobile navigation' })
    const tabs = nav.querySelectorAll('button')
    expect(tabs[0]).toHaveTextContent('Dashboard')
    fireEvent.click(tabs[0])
    expect(navigateSpy).toHaveBeenCalledWith('/')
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

  // ============================================================
  // Story 4.1 — auth-aware routing tests
  // ============================================================

  it('/login route renders LoginForm and bypasses Layout (Story 4.1)', async () => {
    mockAuthState.user = null
    mockAuthState.isAuthenticated = false
    const originalPath = window.location.pathname
    window.history.pushState({}, '', '/login')
    try {
      renderApp()
      await waitFor(() => {
        expect(
          screen.getByRole('button', { name: /^log in$/i }),
        ).toBeInTheDocument()
      })
      // No <Sidebar> chrome — the "Pages" heading is owned by
      // `<Layout>`, which never mounts on /login.
      expect(screen.queryByText(/^pages$/i)).not.toBeInTheDocument()
    } finally {
      window.history.pushState({}, '', originalPath)
    }
  })

  it('/page/:id without auth redirects to /login via RequireAuth (Story 4.1)', async () => {
    mockAuthState.user = null
    mockAuthState.isAuthenticated = false
    const originalPath = window.location.pathname
    window.history.pushState({}, '', '/page/some-page-id')
    try {
      renderApp()
      // RequireAuth renders <Navigate to="/login"> which updates
      // window.location synchronously. The login form should appear.
      await waitFor(() => {
        expect(
          screen.getByRole('button', { name: /^log in$/i }),
        ).toBeInTheDocument()
      })
    } finally {
      window.history.pushState({}, '', originalPath)
    }
  })

  it('/login when already authenticated triggers a redirect to / (Story 4.1)', async () => {
    // mockAuthState defaults to authenticated. /login mount should
    // call navigate('/', replace) via the LoginRoute's useEffect.
    const originalPath = window.location.pathname
    window.history.pushState({}, '', '/login')
    try {
      renderApp()
      await waitFor(() => {
        expect(navigateSpy).toHaveBeenCalledWith('/', { replace: true })
      })
    } finally {
      window.history.pushState({}, '', originalPath)
    }
  })

  it('/wall/:id remains accessible without user auth (Story 4.5 territory)', async () => {
    mockAuthState.user = null
    mockAuthState.isAuthenticated = false
    const apiAny = api as unknown as { getPage?: ReturnType<typeof vi.fn> }
    apiAny.getPage = vi.fn().mockResolvedValue({
      id: 'wall-d',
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
    })
    const originalPath = window.location.pathname
    window.history.pushState({}, '', '/wall/wall-d')
    try {
      renderApp()
      // Wall route renders even when user is null; the user-token auth
      // doesn't gate it (Story 4.5 device-token will).
      await waitFor(
        () => {
          expect(
            screen.getByRole('heading', { level: 1, name: /kitchen/i }),
          ).toBeInTheDocument()
        },
        { timeout: 5000 },
      )
      // The login form must NOT have rendered.
      expect(
        screen.queryByRole('button', { name: /^log in$/i }),
      ).not.toBeInTheDocument()
    } finally {
      window.history.pushState({}, '', originalPath)
      document.documentElement.classList.remove('wall')
    }
  })

  // ============================================================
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
