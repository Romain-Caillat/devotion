import { fireEvent, render, screen, within } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import { MemoryRouter } from 'react-router'
import { Sidebar } from './Sidebar'
import { SECTION_BODY_CLASS } from './sidebarIndent'
import type { Block } from '@/lib/types'

function makeBlock(overrides: Partial<Block> & { id: string; type: Block['type'] }): Block {
  return {
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: overrides.id },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-28T00:00:00Z',
    updatedAt: '2026-04-28T00:00:00Z',
    ...overrides,
  } as Block
}

function renderSidebar(props: Partial<React.ComponentProps<typeof Sidebar>> = {}) {
  const defaults = {
    pages: [],
    activePage: undefined,
    collapsed: false,
    loading: false,
    favorites: [],
    recent: [],
    onCreatePage: vi.fn(),
    onCreateDatabase: vi.fn(),
    onCreateDashboard: vi.fn(),
    onSelectPage: vi.fn(),
    onMovePage: vi.fn(),
    onDeletePage: vi.fn(),
    onDuplicatePage: vi.fn(),
    onToggleFavorite: vi.fn(),
    isFavorite: () => false,
    onRenamePage: vi.fn(),
    onOpenTrash: vi.fn(),
    onToggleCollapse: vi.fn(),
  }
  const merged = { ...defaults, ...props }
  return {
    ...merged,
    ...render(
      <MemoryRouter>
        <Sidebar {...merged} />
      </MemoryRouter>,
    ),
  }
}

describe('Sidebar (Story 3.1 — dashboards)', () => {
  it('"+ New dashboard" dropdown item invokes onCreateDashboard', () => {
    const onCreateDashboard = vi.fn()
    renderSidebar({ onCreateDashboard })

    // Open the "+" dropdown.
    fireEvent.click(screen.getByRole('button', { name: 'Create new' }))
    const item = screen.getByRole('menuitem', { name: /create new dashboard/i })
    fireEvent.click(item)
    expect(onCreateDashboard).toHaveBeenCalledTimes(1)
  })

  it('Dashboards section header is visible even when there are zero dashboards (Story 3.5)', () => {
    const pages = [
      makeBlock({ id: 'p1', type: 'page' }),
      makeBlock({ id: 'c1', type: 'collection' }),
    ]
    renderSidebar({ pages })

    // Story 3.5 inverts the Story 3.1 contract: the Dashboards header
    // stays mounted with the per-section "+" affordance even when the
    // user has no dashboards yet, so the create CTA is reachable in
    // one click instead of two (global "+" dropdown).
    expect(
      screen.getByRole('button', { name: /dashboards/i }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'New dashboard' }),
    ).toBeInTheDocument()
    // AC1.3 — the Dashboards section's <ul> body must be empty when
    // there are zero dashboards. We can't assert "no listitems anywhere"
    // (PageTree below exposes one listitem per page/collection row), so
    // we scope to the Dashboards section header's parent and assert
    // there's no dashboard listitem inside it.
    const dashboardsHeader = screen.getByRole('button', { name: /dashboards/i })
    const dashboardsSection = dashboardsHeader.closest('div')?.parentElement
    expect(dashboardsSection).not.toBeNull()
    expect(
      within(dashboardsSection as HTMLElement).queryAllByRole('listitem'),
    ).toHaveLength(0)
  })

  it('clicking the Dashboards section "+" button calls onCreateDashboard (Story 3.5)', () => {
    const onCreateDashboard = vi.fn()
    renderSidebar({ onCreateDashboard, pages: [] })

    fireEvent.click(screen.getByRole('button', { name: 'New dashboard' }))
    expect(onCreateDashboard).toHaveBeenCalledTimes(1)
  })

  it('"+" button is rendered ONLY in the Dashboards section, not in Favorites or Recent (Story 3.5)', () => {
    const pages = [
      makeBlock({ id: 'p1', type: 'page', properties: { title: 'P' } }),
      makeBlock({ id: 'd1', type: 'dashboard', properties: { title: 'Home' } }),
    ]
    renderSidebar({
      pages,
      favorites: ['p1'],
      recent: ['p1'],
    })

    // Exactly one "New dashboard" button (the Dashboards section header).
    // Favorites and Recent must NOT mint their own create CTAs.
    expect(
      screen.getAllByRole('button', { name: 'New dashboard' }),
    ).toHaveLength(1)

    // The Favorites and Recent section headers exist, but a section
    // create button (Plus icon with a `New ...` aria-label) does not.
    expect(
      screen.queryByRole('button', { name: /^new favorite$/i }),
    ).toBeNull()
    expect(
      screen.queryByRole('button', { name: /^new recent$/i }),
    ).toBeNull()
  })

  it('right-click on a dashboard row opens a context menu with Rename / Add to favorites / Copy link / Delete (Story 3.5)', () => {
    const pages = [
      makeBlock({ id: 'd1', type: 'dashboard', properties: { title: 'Home' } }),
    ]
    renderSidebar({ pages })

    const row = screen.getByRole('button', { name: /home/i })
    fireEvent.contextMenu(row)

    expect(
      screen.getByRole('menuitem', { name: /^rename$/i }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('menuitem', { name: /add to favorites/i }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('menuitem', { name: /copy link/i }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('menuitem', { name: /^delete$/i }),
    ).toBeInTheDocument()
    // Duplicate is intentionally absent for dashboards (backend
    // duplicate_page rejects non-page kinds).
    expect(
      screen.queryByRole('menuitem', { name: /^duplicate$/i }),
    ).toBeNull()
  })

  it('clicking Rename in a dashboard row context menu calls onRenamePage (Story 3.5)', () => {
    const onRenamePage = vi.fn()
    const pages = [
      makeBlock({ id: 'd1', type: 'dashboard', properties: { title: 'Home' } }),
    ]
    renderSidebar({ pages, onRenamePage })

    fireEvent.contextMenu(screen.getByRole('button', { name: /home/i }))
    fireEvent.click(screen.getByRole('menuitem', { name: /^rename$/i }))
    expect(onRenamePage).toHaveBeenCalledWith('d1')
  })

  it('clicking Delete in a dashboard row context menu calls onDeletePage (Story 3.5)', () => {
    const onDeletePage = vi.fn()
    const pages = [
      makeBlock({ id: 'd1', type: 'dashboard', properties: { title: 'Home' } }),
    ]
    renderSidebar({ pages, onDeletePage })

    fireEvent.contextMenu(screen.getByRole('button', { name: /home/i }))
    fireEvent.click(screen.getByRole('menuitem', { name: /^delete$/i }))
    expect(onDeletePage).toHaveBeenCalledWith('d1')
  })

  it('Add to favorites label flips to Remove from favorites when isFavorite returns true (Story 3.5)', () => {
    const pages = [
      makeBlock({ id: 'd1', type: 'dashboard', properties: { title: 'Home' } }),
    ]
    renderSidebar({ pages, isFavorite: () => true })

    fireEvent.contextMenu(screen.getByRole('button', { name: /home/i }))
    expect(
      screen.getByRole('menuitem', { name: /remove from favorites/i }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('menuitem', { name: /add to favorites/i }),
    ).toBeNull()
  })

  it('clicking Copy link writes the dashboard URL to navigator.clipboard.writeText (Story 3.5)', () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    })

    const pages = [
      makeBlock({ id: 'd1', type: 'dashboard', properties: { title: 'Home' } }),
    ]
    renderSidebar({ pages })

    fireEvent.contextMenu(screen.getByRole('button', { name: /home/i }))
    fireEvent.click(screen.getByRole('menuitem', { name: /copy link/i }))
    expect(writeText).toHaveBeenCalledWith(
      expect.stringMatching(/\/dashboard\/d1$/),
    )
  })

  // `platform/unify-item-menus` — Favorites and Recent rows carry the
  // same item menu as the other sections, so a favorite can be removed
  // from the Favorites list itself.
  function sectionRow(sectionName: RegExp, rowName: RegExp) {
    const header = screen.getByRole('button', { name: sectionName })
    // Walk up: header → flex-wrapper div → outer section div (`mb-1`).
    const section = header.closest('div')?.parentElement as HTMLElement
    return within(section).getByRole('button', { name: rowName })
  }

  it('a Favorites row opens the item menu; Remove from favorites calls onToggleFavorite', () => {
    const onToggleFavorite = vi.fn()
    const pages = [
      makeBlock({ id: 'p1', type: 'page', properties: { title: 'My page' } }),
    ]
    renderSidebar({ pages, favorites: ['p1'], isFavorite: () => true, onToggleFavorite })

    fireEvent.contextMenu(sectionRow(/favorites/i, /my page/i))
    expect(screen.getByRole('menuitem', { name: /^rename$/i })).toBeInTheDocument()
    expect(screen.getByRole('menuitem', { name: /copy link/i })).toBeInTheDocument()
    expect(screen.getByRole('menuitem', { name: /^delete$/i })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('menuitem', { name: /remove from favorites/i }))
    expect(onToggleFavorite).toHaveBeenCalledWith('p1')
  })

  it('a Recent row opens the item menu from the keyboard (Shift+F10)', async () => {
    const onDeletePage = vi.fn()
    const pages = [
      makeBlock({ id: 'p1', type: 'page', properties: { title: 'My page' } }),
    ]
    renderSidebar({ pages, recent: ['p1'], onDeletePage })

    const row = sectionRow(/recent/i, /my page/i)
    row.focus()
    fireEvent.keyDown(row, { key: 'F10', shiftKey: true })
    fireEvent.click(await screen.findByRole('menuitem', { name: /^delete$/i }))
    expect(onDeletePage).toHaveBeenCalledWith('p1')
  })

  it('Dashboards section renders with the dashboard pages when at least one exists, and the page tree excludes dashboards', () => {
    const pages = [
      makeBlock({ id: 'p1', type: 'page', properties: { title: 'My page' } }),
      makeBlock({ id: 'd1', type: 'dashboard', properties: { title: 'Home' } }),
    ]
    renderSidebar({ pages })

    // Section header is announced as a button (collapsible) with the
    // "Dashboards" label.
    expect(
      screen.getByRole('button', { name: /dashboards/i }),
    ).toBeInTheDocument()
    // The dashboard appears in the Dashboards section.
    expect(screen.getByText('Home')).toBeInTheDocument()

    // The page tree section title is "Pages" — confirm the page is
    // still there but the dashboard is NOT (it was filtered out before
    // PageTree rendered).
    expect(screen.getByText('My page')).toBeInTheDocument()
    // The dashboard appears EXACTLY once in the DOM (Dashboards section
    // only — not duplicated into the page tree).
    expect(screen.getAllByText('Home')).toHaveLength(1)
  })

  // Story 3.6 — the per-row context menu in the Dashboards section
  // gains an "Open in wall mode" item that navigates to /wall/{id}.
  describe('Open in wall mode (Story 3.6)', () => {
    it('right-click on a dashboard row exposes "Open in wall mode" menuitem', async () => {
      const pages = [
        makeBlock({
          id: 'd-wall',
          type: 'dashboard',
          properties: { title: 'Kitchen' },
        }),
      ]
      renderSidebar({ pages })
      const row = screen.getByRole('button', { name: /kitchen/i })
      fireEvent.contextMenu(row)
      expect(
        await screen.findByRole('menuitem', { name: /open in wall mode/i }),
      ).toBeInTheDocument()
    })

    it('clicking "Open in wall mode" navigates to /wall/{id}', async () => {
      // Because Sidebar uses MemoryRouter without a /wall/:id route,
      // we capture useNavigate calls via a Routes spy that listens to
      // location changes. Simpler: spy on history.pushState via a
      // listener on the global location object inside the Memory
      // router. We instead use a custom Route shim to read the
      // current pathname.
      const pages = [
        makeBlock({
          id: 'd-wall',
          type: 'dashboard',
          properties: { title: 'Kitchen' },
        }),
      ]

      // Render Sidebar inside a MemoryRouter that exposes the current
      // path via a sentinel `<Routes>` arm. We compose the harness
      // here instead of via `renderSidebar` because we need access to
      // the router internals.
      const defaults = {
        pages,
        activePage: undefined,
        collapsed: false,
        loading: false,
        favorites: [],
        recent: [],
        onCreatePage: vi.fn(),
        onCreateDatabase: vi.fn(),
        onCreateDashboard: vi.fn(),
        onSelectPage: vi.fn(),
        onMovePage: vi.fn(),
        onDeletePage: vi.fn(),
        onDuplicatePage: vi.fn(),
        onToggleFavorite: vi.fn(),
        isFavorite: () => false,
        onRenamePage: vi.fn(),
        onOpenTrash: vi.fn(),
        onToggleCollapse: vi.fn(),
      }
      const { useLocation } = await import('react-router')
      function PathSentinel() {
        const loc = useLocation()
        return <div data-testid="path">{loc.pathname}</div>
      }
      render(
        <MemoryRouter>
          <Sidebar {...defaults} />
          <PathSentinel />
        </MemoryRouter>,
      )

      const row = screen.getByRole('button', { name: /kitchen/i })
      fireEvent.contextMenu(row)
      const item = await screen.findByRole('menuitem', {
        name: /open in wall mode/i,
      })
      fireEvent.click(item)

      // The PathSentinel reflects the post-click pathname.
      expect(screen.getByTestId('path').textContent).toBe('/wall/d-wall')
    })
  })
})

describe('Sidebar (global-query/save-global-views)', () => {
  it('lists a saved view in the Views section, not in the page tree', () => {
    const pages = [
      makeBlock({ id: 'p1', type: 'page', properties: { title: 'Notes' } }),
      makeBlock({ id: 'v1', type: 'global-view', properties: { title: 'Due soon' } }),
    ]
    renderSidebar({ pages, onCreateView: vi.fn() })
    expect(screen.getAllByText('Due soon')).toHaveLength(1)
    const views = screen.getByRole('button', { name: /views/i }).closest('div.mb-1') as HTMLElement
    expect(within(views).getByText('Due soon')).toBeInTheDocument()
    expect(within(views).queryByText('Notes')).not.toBeInTheDocument()
  })

  it('"New view" in the create menu invokes onCreateView', () => {
    const onCreateView = vi.fn()
    renderSidebar({ onCreateView })
    fireEvent.click(screen.getByRole('button', { name: 'Create new' }))
    fireEvent.click(screen.getByRole('menuitem', { name: /create new view/i }))
    expect(onCreateView).toHaveBeenCalledTimes(1)
  })

  it('says on hover what the Views "+" creates', () => {
    renderSidebar({ onCreateView: vi.fn() })
    expect(screen.getByRole('button', { name: 'New view' })).toHaveAttribute(
      'title',
      'A list that gathers dates, amounts or places from all your databases',
    )
  })
})

// Debug feedback — "VS Code-like indentation": every section body sits
// one step in behind the same guide, so entries read as children of
// their header whatever the section.
describe('Sidebar indentation', () => {
  it('nests dashboards, views and pages in the same indented, guided body', () => {
    const pages = [
      makeBlock({ id: 'p1', type: 'page', properties: { title: 'A page' } }),
      makeBlock({ id: 'd1', type: 'dashboard', properties: { title: 'A dashboard' } }),
      makeBlock({ id: 'v1', type: 'global-view', properties: { title: 'A view' } }),
    ]
    renderSidebar({ pages, onCreateView: vi.fn() })
    const bodyClasses = SECTION_BODY_CLASS.split(' ')
    for (const title of ['A dashboard', 'A view', 'A page']) {
      const body = screen.getByText(title).closest('.border-l')
      expect(body, title).not.toBeNull()
      for (const c of bodyClasses) expect(body!.classList.contains(c), `${title}: ${c}`).toBe(true)
    }
  })
})
