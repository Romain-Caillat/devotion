import { render, screen, fireEvent, waitFor, within } from '@testing-library/react'
import { describe, it, expect, vi, beforeAll, beforeEach, afterEach } from 'vitest'
import axe from 'axe-core'
import { Provider as UrqlProvider, Client, fetchExchange } from 'urql'
import App from './App'
import * as api from '@/lib/api'
import { makeBlock, makePage, stubViewport } from '@/test-fixtures'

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
  // intelligence/answer-questions — the sidebar's question bar reads the
  // chosen model through these.
  apiRequest: vi.fn().mockRejectedValue(new Error('not in tests')),
  apiStream: vi.fn().mockRejectedValue(new Error('not in tests')),
  getBackupStatus: vi.fn().mockRejectedValue(new Error('not in tests')),
  listAuditEvents: vi.fn().mockRejectedValue(new Error('not in tests')),
  getSetupStatus: vi.fn().mockResolvedValue({ needs_setup: false }),
  listDeviceRequests: vi.fn().mockResolvedValue([]),
  listPageTree: vi.fn().mockResolvedValue([]),
  createPage: vi.fn().mockResolvedValue({
    id: 'test-uuid-1',
    type: 'page',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: 'Untitled' },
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
  // access/register-devices — the paired-display wall.
  setDeviceMode: vi.fn(),
  getDeviceSelf: vi.fn(),
  unpairDevice: vi.fn().mockResolvedValue(undefined),
  listDevices: vi.fn().mockResolvedValue([]),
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
  // The wall tests render a lazy route whose chunk (the dashboard feature)
  // is the heaviest module graph in the app. Transforming it cold inside
  // the test races the waitFor under a loaded machine; warm it once here.
  beforeAll(async () => {
    await import('@/features/dashboard')
  }, 60000)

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
      alive: true,
      createdBy: null,
      updatedBy: null,
      createdAt: '2026-09-25T00:00:00Z',
      updatedAt: '2026-09-25T00:00:00Z',
    }) as never

  // intelligence/answer-questions — Ctrl/⌘+Shift+K asks Devotion,
  // Ctrl/⌘+K still searches.
  it('opens the question panel on Ctrl+Shift+K and keeps Ctrl+K for search', async () => {
    renderApp()
    await screen.findByRole('button', { name: /ask devotion/i })
    fireEvent.keyDown(window, { key: 'K', ctrlKey: true, shiftKey: true })
    expect(await screen.findByRole('dialog', { name: 'Ask Devotion' })).toBeInTheDocument()
    expect(screen.queryByPlaceholderText('Search or do something…')).not.toBeInTheDocument()
    fireEvent.keyDown(window, { key: 'k', ctrlKey: true })
    expect(screen.getByPlaceholderText('Search or do something…')).toBeInTheDocument()
  })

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

  // capture/sync-mailboxes — mails are the signed-in person's own, on a
  // trusted device. A share link never mounts this layout.
  it('offers Mail in the sidebar to a signed-in person', async () => {
    renderApp()
    fireEvent.click(await screen.findByRole('button', { name: 'Mail' }))
    expect(navigateSpy).toHaveBeenCalledWith('/mails')
  })

  it('hides Mail on a paired restricted device', async () => {
    localStorage.setItem('devotion.pairedDevice', JSON.stringify({ id: 'dev-1', name: 'Kitchen wall' }))
    try {
      renderApp()
      expect(await screen.findByText('Pages')).toBeInTheDocument()
      expect(screen.getByRole('button', { name: 'Calendar' })).toBeInTheDocument()
      expect(screen.queryByRole('button', { name: 'Mail' })).toBeNull()
    } finally {
      localStorage.removeItem('devotion.pairedDevice')
    }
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
          screen.getByRole('heading', { name: /log in to devotion/i }),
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
          screen.getByRole('heading', { name: /log in to devotion/i }),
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

  // access/register-devices — a paired wall display needs no sign-in:
  // it reads through its own device access.
  describe('on a paired wall display', () => {
    const kitchen = {
      id: 'wall-dash',
      type: 'dashboard',
      parentId: null,
      sortOrder: 0,
      version: 1,
      properties: { title: 'Kitchen', layout: [] },
      alive: true,
      createdBy: null,
      updatedBy: null,
      createdAt: '2026-04-29T00:00:00Z',
      updatedAt: '2026-04-29T00:00:00Z',
    }
    beforeEach(() => {
      mockAuthState.user = null
      mockAuthState.isAuthenticated = false
      localStorage.setItem(
        'devotion.pairedDevice',
        JSON.stringify({ id: 'dev-1', name: 'Kitchen wall' }),
      )
      window.history.pushState({}, '', '/wall/wall-dash')
    })
    afterEach(() => {
      localStorage.removeItem('devotion.pairedDevice')
      document.documentElement.classList.remove('wall')
    })

    it('opens its dashboard without asking anyone to log in', async () => {
      vi.mocked(api.getDeviceSelf).mockResolvedValue({
        id: 'dev-1',
        name: 'Kitchen wall',
        allowedActions: [],
        dashboards: [{ id: 'wall-dash', title: 'Kitchen' }],
      })
      vi.mocked(api.getPage).mockResolvedValue(kitchen as never)
      renderApp()
      expect(
        await screen.findByRole('heading', { level: 1, name: /kitchen/i }, { timeout: 10000 }),
      ).toBeInTheDocument()
      expect(screen.queryByRole('heading', { name: /log in to devotion/i })).not.toBeInTheDocument()
    }, 15000)

    it('goes blank once the device is revoked', async () => {
      vi.mocked(api.getDeviceSelf).mockRejectedValue(
        new api.ApiError('revoked', 'INVALID_DEVICE_TOKEN'),
      )
      vi.mocked(api.getPage).mockResolvedValue(kitchen as never)
      renderApp()
      expect(
        await screen.findByRole('heading', { name: /no longer connected/i }),
      ).toBeInTheDocument()
      expect(screen.queryByRole('heading', { name: /kitchen/i })).not.toBeInTheDocument()
      // This browser forgets it was a device, once the wall's vault is gone.
      await waitFor(() => expect(localStorage.getItem('devotion.pairedDevice')).toBeNull())
    }, 15000)
  })

  // access/enforce-write-authorization — the server refuses anonymous
  // reads, so a signed-out wall that is not a paired display goes
  // through the login screen.
  it('/wall/:id asks a signed-out visitor to log in', async () => {
    mockAuthState.user = null
    mockAuthState.isAuthenticated = false
    const originalPath = window.location.pathname
    window.history.pushState({}, '', '/wall/wall-d')
    try {
      renderApp()
      expect(await screen.findByRole('heading', { name: /log in to devotion/i })).toBeInTheDocument()
      expect(screen.queryByRole('heading', { level: 1, name: /kitchen/i })).not.toBeInTheDocument()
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
        { timeout: 10000 },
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
  }, 15000)
})

// platform/adapt-mobile-layout — phone shell.
describe('App on a phone-sized viewport', () => {
  let restoreViewport: () => void
  beforeEach(() => {
    vi.clearAllMocks()
    navigateSpy.mockClear()
    mockAuthState.user = { id: 'test-user', email: 'test@example.com' }
    mockAuthState.isAuthenticated = true
    restoreViewport = stubViewport(true)
    // The wall tests above seed a persistent dashboard tree; with
    // `/` redirecting to the home dashboard it would leak in here.
    vi.mocked(api.listPageTree).mockResolvedValue([])
    // Start on the home route even if an earlier test left the URL elsewhere.
    window.history.pushState({}, '', '/')
  })
  afterEach(() => restoreViewport())

  const aside = () => document.querySelector('aside') as HTMLElement

  it('shows the bottom navigation and the create button instead of the sidebar', async () => {
    renderApp()
    expect(
      await screen.findByRole('navigation', { name: 'Main navigation' }),
    ).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Create' })).toBeInTheDocument()
    // The drawer starts closed and out of the tab order.
    expect(aside()).toHaveAttribute('inert')
    expect(aside().className).toContain('-translate-x-full')
    // The floating desktop toggle would sit over the page title.
    expect(screen.queryByRole('button', { name: 'Open sidebar' })).not.toBeInTheDocument()
  })

  it('opens the page drawer from the bottom bar and closes it from the backdrop', async () => {
    renderApp()
    fireEvent.click(await screen.findByRole('button', { name: 'Pages' }))
    expect(aside()).not.toHaveAttribute('inert')
    expect(screen.getByRole('button', { name: 'Pages' })).toHaveAttribute('aria-current', 'page')

    fireEvent.click(screen.getByTestId('sidebar-backdrop'))
    expect(aside()).toHaveAttribute('inert')
    expect(screen.queryByTestId('sidebar-backdrop')).not.toBeInTheDocument()
  })

  it('closes the drawer on Escape', async () => {
    renderApp()
    fireEvent.click(await screen.findByRole('button', { name: 'Pages' }))
    fireEvent.keyDown(window, { key: 'Escape' })
    expect(aside()).toHaveAttribute('inert')
  })

  it('closes the drawer on a quick leftward swipe, not on a scroll', async () => {
    renderApp()
    fireEvent.click(await screen.findByRole('button', { name: 'Pages' }))
    const el = aside()
    // A vertical scroll through the tree keeps it open.
    fireEvent.touchStart(el, { touches: [{ clientX: 200, clientY: 100 }] })
    fireEvent.touchMove(el, { touches: [{ clientX: 195, clientY: 200 }] })
    fireEvent.touchEnd(el, { changedTouches: [{ clientX: 190, clientY: 300 }] })
    expect(aside()).not.toHaveAttribute('inert')
    // A swipe to the left closes it.
    fireEvent.touchStart(el, { touches: [{ clientX: 250, clientY: 100 }] })
    fireEvent.touchMove(el, { touches: [{ clientX: 200, clientY: 105 }] })
    fireEvent.touchEnd(el, { changedTouches: [{ clientX: 120, clientY: 110 }] })
    expect(aside()).toHaveAttribute('inert')
  })

  it('closes the drawer when a page is picked, so it never stays over the content', async () => {
    vi.mocked(api.listPageTree).mockResolvedValueOnce([makePage('p-1', 'Groceries')])
    renderApp()
    fireEvent.click(await screen.findByRole('button', { name: 'Pages' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Groceries' }))
    expect(navigateSpy).toHaveBeenCalledWith('/page/p-1')
    expect(aside()).toHaveAttribute('inert')
  })

  // dashboards/set-home-screen + platform/adapt-mobile-layout — ONE
  // bottom bar, whose first tab is home and targets the home dashboard.
  it('has Home as the first tab of its single bottom bar, opening the home dashboard', async () => {
    vi.mocked(api.listPageTree).mockResolvedValueOnce([
      makeBlock('d-home', { type: 'dashboard', properties: { title: 'Overview', layout: [] } }),
    ])
    renderApp()
    await waitFor(() => expect(window.location.pathname).toBe('/dashboard/d-home'))
    expect(screen.getAllByRole('navigation', { name: 'Main navigation' })).toHaveLength(1)
    const tabs = screen
      .getByRole('navigation', { name: 'Main navigation' })
      .querySelectorAll('button')
    expect(tabs[0]).toHaveTextContent('Home')
    expect(tabs[0]).toHaveAttribute('aria-current', 'page')
    // Tapping Home with the drawer open closes it and goes home.
    // `<Navigate>` updates window.location before the router re-renders
    // with it: a tap in between opens the drawer on `/`, which the
    // redirect then closes. Tap again until it opens on the dashboard.
    const pages = screen.getByRole('button', { name: 'Pages' })
    await waitFor(() => {
      if (aside().hasAttribute('inert')) fireEvent.click(pages)
      expect(aside()).not.toHaveAttribute('inert')
    })
    fireEvent.click(tabs[0])
    expect(navigateSpy).toHaveBeenCalledWith('/dashboard/d-home')
    expect(aside()).toHaveAttribute('inert')
  })

  it('closes the drawer when its Home row is tapped on the home screen', async () => {
    renderApp()
    fireEvent.click(await screen.findByRole('button', { name: 'Pages' }))
    const row = within(aside()).getByRole('button', { name: 'Home' })
    fireEvent.click(row)
    expect(navigateSpy).toHaveBeenCalledWith('/')
    expect(aside()).toHaveAttribute('inert')
  })

  it('offers page, database and dashboard creation from the floating button', async () => {
    renderApp()
    fireEvent.click(await screen.findByRole('button', { name: 'Create' }))
    const item = await screen.findByRole('menuitem', { name: /new page/i })
    // The menu is a bottom sheet: the docking CSS targets the popup as the
    // direct child of the `[data-sheet]` positioner.
    expect(
      document.querySelector('[data-sheet] > [data-slot="dropdown-menu-content"]'),
    ).not.toBeNull()
    fireEvent.click(item)
    await waitFor(() => expect(api.createPage).toHaveBeenCalledTimes(1))
  })

  it('passes axe-core accessibility check in the phone shell', async () => {
    const { container } = renderApp()
    await screen.findByRole('navigation', { name: 'Main navigation' })
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})

describe('App on a desktop viewport', () => {
  beforeEach(() => {
    vi.mocked(api.listPageTree).mockResolvedValue([])
    window.history.pushState({}, '', '/')
  })
  it('mounts no bottom navigation', async () => {
    renderApp()
    await screen.findByText('Pages')
    expect(
      screen.queryByRole('navigation', { name: 'Main navigation' }),
    ).not.toBeInTheDocument()
    expect(document.querySelector('aside')).not.toHaveAttribute('inert')
  })
})
