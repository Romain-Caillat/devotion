import { afterEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { DashboardGrid } from './DashboardGrid'
import type { Block, WidgetLayoutEntry } from '@/lib/types'
import type { BlockChangeEvent } from '@/lib/useBlockChangeSubscription'

// Story 3.3 — when entries are non-empty, `<DashboardGrid>` renders
// `<WidgetFrame>`s which dispatch on entry.type to widget bodies. The
// bodies fetch via `listFilteredCollectionEntries` and subscribe via
// `useBlockChangeSubscription`. Mock both so the populated-grid tests
// don't try to hit a real GraphQL client.
vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: (cb: (event: BlockChangeEvent) => void) => {
    void cb
  },
}))

vi.mock('@/lib/api', () => ({
  addWidget: vi.fn(),
  patchWidget: vi.fn(),
  removeWidget: vi.fn(),
  listPageTree: vi.fn().mockResolvedValue([]),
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

afterEach(() => vi.clearAllMocks())

function withRouter(node: React.ReactNode) {
  return <MemoryRouter>{node}</MemoryRouter>
}

const DASHBOARD_ID = 'dash-1'

describe('DashboardGrid (Story 3.1 + 3.2 — empty + populated grid)', () => {
  it('renders the empty state region when entries is empty', () => {
    render(<DashboardGrid entries={[]} dashboardId={DASHBOARD_ID} />)
    expect(
      screen.getByRole('region', { name: /empty dashboard/i }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { name: /this dashboard is empty/i }),
    ).toBeInTheDocument()
  })

  it('renders a functional "Add your first widget" CTA in the empty state', () => {
    render(<DashboardGrid entries={[]} dashboardId={DASHBOARD_ID} />)
    const cta = screen.getByRole('button', { name: /add your first widget/i })
    // Story 3.2 — the CTA is now functional. No native `disabled`,
    // no `aria-disabled`. `aria-describedby` still ties to the helper
    // sentence so SR users discover the picker behaviour.
    expect(cta).not.toBeDisabled()
    expect(cta).not.toHaveAttribute('aria-disabled', 'true')
    expect(cta).toHaveAttribute('aria-describedby', 'add-widget-hint')
  })

  it('renders the empty state outside the grid so contain: paint cannot clip the CTA', () => {
    const { container } = render(
      <DashboardGrid entries={[]} dashboardId={DASHBOARD_ID} />,
    )
    const grid = container.querySelector('[data-testid="dashboard-grid"]') as HTMLElement
    const region = screen.getByRole('region', { name: /empty dashboard/i })
    expect(grid.contains(region)).toBe(false)
  })

  it('applies contain: layout paint inline on the grid wrapper', () => {
    const { container } = render(
      <DashboardGrid entries={[]} dashboardId={DASHBOARD_ID} />,
    )
    const grid = container.querySelector('[data-testid="dashboard-grid"]') as HTMLElement
    expect(grid).not.toBeNull()
    expect(grid.style.contain).toBe('layout paint')
  })

  it('uses 12-column responsive Tailwind utilities on the grid wrapper', () => {
    const { container } = render(
      <DashboardGrid entries={[]} dashboardId={DASHBOARD_ID} />,
    )
    const grid = container.querySelector('[data-testid="dashboard-grid"]') as HTMLElement
    expect(grid.className).toContain('grid-cols-1')
    expect(grid.className).toContain('md:grid-cols-12')
    expect(grid.className).toContain('gap-4')
    expect(grid.className).toContain('md:gap-8')
    expect(grid.className).toContain('xl:gap-4')
    expect(grid.className).not.toContain('lg:gap-4')
  })

  it('renders one <WidgetFrame> per layout entry (Story 3.2 + 3.3)', () => {
    const entries: WidgetLayoutEntry[] = [
      {
        id: 'w-1',
        type: 'text',
        dataSourceId: null,
        x: 0,
        y: 0,
        w: 2,
        h: 2,
        config: { markdown: '' },
      },
      {
        id: 'w-2',
        type: 'list',
        dataSourceId: 'coll-1',
        x: 0,
        y: 0,
        w: 2,
        h: 3,
        config: {},
      },
    ]
    const dataSources = new Map<string, Block | null>([
      [
        'coll-1',
        {
          id: 'coll-1',
          type: 'collection',
          parentId: null,
          sortOrder: 0,
          version: 1,
          properties: { title: 'Tasks' },
          alive: true,
          createdBy: null,
          updatedBy: null,
          createdAt: '',
          updatedAt: '',
        },
      ],
    ])
    render(
      withRouter(
        <DashboardGrid
          entries={entries}
          dataSources={dataSources}
          dashboardId={DASHBOARD_ID}
        />,
      ),
    )
    const text = screen.getByRole('region', { name: /text widget/i })
    const list = screen.getByRole('region', { name: /list of tasks/i })
    expect(text).toBeInTheDocument()
    expect(list).toBeInTheDocument()
  })

  it('leaves out a widget whose source resolved to nothing (unreadable or deleted)', () => {
    // access/hide-inaccessible-objects — absent, not greyed out.
    const entries: WidgetLayoutEntry[] = [
      {
        id: 'w-hidden',
        type: 'metrics',
        dataSourceId: 'hidden-coll',
        x: 0,
        y: 0,
        w: 1,
        h: 2,
        config: { aggregate: 'count', property: null },
      },
      {
        id: 'w-text',
        type: 'text',
        dataSourceId: null,
        x: 3,
        y: 0,
        w: 1,
        h: 1,
        config: { markdown: 'hello' },
      },
    ]
    const dataSources = new Map<string, Block | null>([['hidden-coll', null]])
    const { rerender } = render(
      withRouter(
        <DashboardGrid entries={entries} dataSources={dataSources} dashboardId={DASHBOARD_ID} />,
      ),
    )
    expect(screen.queryByText(/unknown source/i)).not.toBeInTheDocument()
    expect(screen.queryByText(/not found/i)).not.toBeInTheDocument()
    expect(screen.getAllByRole('region')).toHaveLength(1)

    // Edit mode still shows it, so an editor can remove or re-target it.
    rerender(
      withRouter(
        <DashboardGrid
          entries={entries}
          dataSources={dataSources}
          dashboardId={DASHBOARD_ID}
          editMode
        />,
      ),
    )
    expect(screen.getAllByRole('region')).toHaveLength(2)
  })

  it('says it is loading while a dataSourceId is still resolving', () => {
    const entries: WidgetLayoutEntry[] = [
      {
        id: 'w-3',
        type: 'metrics',
        dataSourceId: 'missing-coll',
        x: 0,
        y: 0,
        w: 1,
        h: 2,
        config: { aggregate: 'count', property: null },
      },
    ]
    const dataSources = new Map<string, Block | null>()
    render(
      withRouter(
        <DashboardGrid
          entries={entries}
          dataSources={dataSources}
          dashboardId={DASHBOARD_ID}
        />,
      ),
    )
    expect(
      screen.getByRole('region', { name: /metrics of loading/i }),
    ).toBeInTheDocument()
    expect(screen.queryByText(/database not found/i)).toBeNull()
  })

  // ---- Story 3.3 — per-type span mapping ----

  it('Metrics 1×2 widget renders at gridColumn span 3 / gridRow span 2', () => {
    const entries: WidgetLayoutEntry[] = [
      {
        id: 'w-met',
        type: 'metrics',
        dataSourceId: 'coll-1',
        x: 0,
        y: 0,
        w: 1,
        h: 2,
        config: { aggregate: 'count', property: null },
      },
    ]
    const { container } = render(
      withRouter(
        <DashboardGrid
          entries={entries}
          dataSources={new Map()}
          dashboardId={DASHBOARD_ID}
        />,
      ),
    )
    const region = container.querySelector('[role="region"]') as HTMLElement
    expect(region.style.gridColumnEnd).toBe('span 3')
    expect(region.style.gridRowEnd).toBe('span 2')
  })

  it('Calendar 4×4 widget renders at gridColumn span 12 / gridRow span 4', () => {
    const entries: WidgetLayoutEntry[] = [
      {
        id: 'w-cal',
        type: 'calendar',
        dataSourceId: 'coll-1',
        x: 0,
        y: 0,
        w: 4,
        h: 4,
        config: { dateProperty: null },
      },
    ]
    const { container } = render(
      withRouter(
        <DashboardGrid
          entries={entries}
          dataSources={new Map()}
          dashboardId={DASHBOARD_ID}
        />,
      ),
    )
    const region = container.querySelector('[role="region"]') as HTMLElement
    expect(region.style.gridColumnEnd).toBe('span 12')
    expect(region.style.gridRowEnd).toBe('span 4')
  })

  it('List 2×3 widget renders at gridColumn span 6 / gridRow span 3', () => {
    const entries: WidgetLayoutEntry[] = [
      {
        id: 'w-list',
        type: 'list',
        dataSourceId: 'coll-1',
        x: 0,
        y: 0,
        w: 2,
        h: 3,
        config: {},
      },
    ]
    const { container } = render(
      withRouter(
        <DashboardGrid
          entries={entries}
          dataSources={new Map()}
          dashboardId={DASHBOARD_ID}
        />,
      ),
    )
    const region = container.querySelector('[role="region"]') as HTMLElement
    expect(region.style.gridColumnEnd).toBe('span 6')
    expect(region.style.gridRowEnd).toBe('span 3')
  })

  it('user-resized widget honours stored w/h regardless of type', () => {
    const entries: WidgetLayoutEntry[] = [
      {
        id: 'w-met-big',
        type: 'metrics',
        dataSourceId: 'coll-1',
        x: 0,
        y: 0,
        w: 2,
        h: 2,
        config: { aggregate: 'count', property: null },
      },
    ]
    const { container } = render(
      withRouter(
        <DashboardGrid
          entries={entries}
          dataSources={new Map()}
          dashboardId={DASHBOARD_ID}
        />,
      ),
    )
    const region = container.querySelector('[role="region"]') as HTMLElement
    expect(region.style.gridColumnEnd).toBe('span 6')
    expect(region.style.gridRowEnd).toBe('span 2')
  })

  // ---- Story 3.4 additions ----

  it('widget at (x=4, y=2) renders gridColumnStart 5 / gridRowStart 3', () => {
    const entries: WidgetLayoutEntry[] = [
      {
        id: 'w-list',
        type: 'list',
        dataSourceId: 'coll-1',
        x: 4,
        y: 2,
        w: 2,
        h: 3,
        config: {},
      },
    ]
    const { container } = render(
      withRouter(
        <DashboardGrid
          entries={entries}
          dataSources={new Map()}
          dashboardId={DASHBOARD_ID}
        />,
      ),
    )
    const region = container.querySelector('[role="region"]') as HTMLElement
    expect(region.style.gridColumnStart).toBe('5')
    expect(region.style.gridColumnEnd).toBe('span 6')
    expect(region.style.gridRowStart).toBe('3')
    expect(region.style.gridRowEnd).toBe('span 3')
  })

  it('widget at (x=8, y=0, w=4, h=4) renders Calendar default at the right edge', () => {
    const entries: WidgetLayoutEntry[] = [
      {
        id: 'w-cal',
        type: 'calendar',
        dataSourceId: 'coll-1',
        x: 8,
        y: 0,
        w: 4,
        h: 4,
        config: { dateProperty: null },
      },
    ]
    const { container } = render(
      withRouter(
        <DashboardGrid
          entries={entries}
          dataSources={new Map()}
          dashboardId={DASHBOARD_ID}
        />,
      ),
    )
    const region = container.querySelector('[role="region"]') as HTMLElement
    expect(region.style.gridColumnStart).toBe('9')
    // 12 - (9-1) = 4 columns of room → defensive clamp pins span at 4.
    expect(region.style.gridColumnEnd).toBe('span 4')
  })

  it('clamps span on stale rows that survived the legacy x+w≤12 rule', () => {
    // (x=10, w=2) was valid under the old rule but renders 6 columns
    // starting at column 11 — defensive clamp pins span at `12 - x = 2`.
    const entries: WidgetLayoutEntry[] = [
      {
        id: 'w-stale',
        type: 'list',
        dataSourceId: 'coll-1',
        x: 10,
        y: 0,
        w: 2,
        h: 2,
        config: {},
      },
    ]
    const { container } = render(
      withRouter(
        <DashboardGrid
          entries={entries}
          dataSources={new Map()}
          dashboardId={DASHBOARD_ID}
        />,
      ),
    )
    const region = container.querySelector('[role="region"]') as HTMLElement
    expect(region.style.gridColumnStart).toBe('11')
    expect(region.style.gridColumnEnd).toBe('span 2')
  })

  it('grid container sets gridAutoRows: 120px so snap math + render agree', () => {
    const { container } = render(
      withRouter(
        <DashboardGrid entries={[]} dashboardId={DASHBOARD_ID} />,
      ),
    )
    const grid = container.querySelector('[data-testid="dashboard-grid"]') as HTMLElement
    expect(grid.style.gridAutoRows).toBe('120px')
  })

  it('grows its rows with the wall\'s larger text, so they do not cut it', () => {
    render(withRouter(<DashboardGrid entries={[]} dashboardId={DASHBOARD_ID} wallMode />))
    expect(screen.getByTestId('dashboard-grid').style.gridAutoRows).toBe('7.5rem')
  })

  it('edit-mode marks the grid container with data-edit-mode="true" and draws no guide lines', () => {
    const entry: WidgetLayoutEntry = {
      id: 'w-1',
      type: 'list',
      dataSourceId: 'coll-1',
      x: 0,
      y: 0,
      w: 2,
      h: 2,
      config: {},
    }
    const { container } = render(
      withRouter(
        <DashboardGrid
          entries={[entry]}
          dataSources={new Map()}
          dashboardId={DASHBOARD_ID}
          editMode
        />,
      ),
    )
    const grid = container.querySelector('[data-testid="dashboard-grid"]') as HTMLElement
    expect(grid.getAttribute('data-edit-mode')).toBe('true')
    expect(grid.style.backgroundImage).toBe('')
  })

  describe('wall mode (Story 3.6)', () => {
    it('forwards wallMode to every WidgetFrame so the header menu is off grid-wide', () => {
      const collection: Block = {
        id: 'coll-1',
        type: 'collection',
        parentId: null,
        sortOrder: 0,
        version: 1,
        properties: { title: 'Tasks' },
        alive: true,
        createdBy: null,
        updatedBy: null,
        createdAt: '',
        updatedAt: '',
      }
      const e1: WidgetLayoutEntry = {
        id: 'w-1',
        type: 'metrics',
        dataSourceId: 'coll-1',
        x: 0,
        y: 0,
        w: 1,
        h: 2,
        config: { aggregate: 'count', property: null },
      }
      const e2: WidgetLayoutEntry = {
        id: 'w-2',
        type: 'metrics',
        dataSourceId: 'coll-1',
        x: 1,
        y: 0,
        w: 1,
        h: 2,
        config: { aggregate: 'count', property: null },
      }
      render(
        withRouter(
          <DashboardGrid
            entries={[e1, e2]}
            dataSources={new Map([['coll-1', collection]])}
            dashboardId={DASHBOARD_ID}
            wallMode
          />,
        ),
      )
      // Wall mode turns every widget's header menu off: no header is
      // has a button and a right-click opens nothing.
      const headers = screen.getAllByText('Tasks').map((el) => el.closest('header')!)
      expect(headers).toHaveLength(2)
      for (const header of headers) {
        expect(within(header).queryByRole('button')).toBeNull()
        fireEvent.contextMenu(header)
      }
      expect(screen.queryByRole('menuitem')).toBeNull()
    })

    it('forwards wallMode to DashboardEmptyState (read-only message, no CTA)', () => {
      render(
        <DashboardGrid entries={[]} dashboardId={DASHBOARD_ID} wallMode />,
      )
      expect(
        screen.queryByRole('button', { name: /add your first widget/i }),
      ).toBeNull()
      expect(
        screen.getByText(/no widgets yet\. add some from the editing dashboard/i),
      ).toBeInTheDocument()
    })
  })
})
