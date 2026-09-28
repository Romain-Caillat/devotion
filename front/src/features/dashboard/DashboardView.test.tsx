import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import { MemoryRouter, Routes, Route, useNavigate } from 'react-router'
import { Toaster } from 'sonner'
import { DashboardView } from './DashboardView'
import { setKeptUser } from '@/lib/offline/kept'
import type { Block, WidgetLayoutEntry } from '@/lib/types'

// Story 3.2 — DashboardView now also calls getBlocksByIds (batched
// data-source title resolution) and the WidgetPicker / WidgetFrame
// children pull addWidget / patchWidget / removeWidget / listPageTree.
// All mocked here.
const hoistedUpdateBlock = vi.hoisted(() => vi.fn())
vi.mock('@/lib/api', () => ({
  getPage: vi.fn(),
  updateBlock: hoistedUpdateBlock,
  // platform/work-offline — titles go out with their base.
  replayTitle: async (id: string, title: string) => ({
    data: await hoistedUpdateBlock(id, { title }),
    superseded: [],
  }),
  getBlocksByIds: vi.fn().mockResolvedValue([]),
  addWidget: vi.fn(),
  patchWidget: vi.fn(),
  removeWidget: vi.fn(),
  patchLayout: vi.fn(),
  listPageTree: vi.fn().mockResolvedValue([]),
  // Story 3.3 — WidgetFrame's body dispatch may render
  // ListWidgetBody / MetricsWidgetBody / CalendarWidgetBody, all of
  // which fetch via listFilteredCollectionEntries on mount;
  // WidgetConfigDialog calls getBlockGql to resolve the picked source's
  // schema. Both must be mocked at the suite level.
  listFilteredCollectionEntries: vi.fn().mockResolvedValue([]),
  createEntry: vi.fn(),
  getBlockGql: vi.fn().mockResolvedValue(null),
  // Story 4.3 — `<DashboardView>` now mounts `<ShareDialog>` which
  // calls `useEffectiveRole` on mount. Default to 'none' to keep the
  // Share trigger hidden.
  getEffectiveRoleOnBlock: vi.fn().mockResolvedValue('none'),
  listPermissionsByObjectGql: vi.fn().mockResolvedValue([]),
  listUsers: vi.fn().mockResolvedValue([]),
  ApiError: class ApiError extends Error {
    code: string
    constructor(message: string, code = 'VALIDATION_ERROR') {
      super(message)
      this.code = code
      this.name = 'ApiError'
    }
  },
}))

// Mock the realtime subscription hook directly. Tests that exercise
// the cross-tab refresh path call `triggerEvent(...)` to drive the
// subscription callback synchronously.
let lastSubscriptionCallback:
  | ((e: {
      id: string
      eventType: 'INSERT' | 'UPDATE' | 'DELETE'
      blockType: string
      parentId: string | null
      collectionId: string | null
    }) => void)
  | null = null
vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: (
    cb: (e: {
      id: string
      eventType: 'INSERT' | 'UPDATE' | 'DELETE'
      blockType: string
      parentId: string | null
      collectionId: string | null
    }) => void,
  ) => {
    lastSubscriptionCallback = cb
  },
}))

import {
  addWidget,
  getBlocksByIds,
  getPage,
  removeWidget,
  updateBlock,
} from '@/lib/api'

function makeDashboard(overrides?: Partial<Block>): Block {
  return {
    id: 'dash-1',
    type: 'dashboard',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: 'Home', layout: [] },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-28T00:00:00Z',
    updatedAt: '2026-04-28T00:00:00Z',
    ...overrides,
  }
}

function makePage(overrides?: Partial<Block>): Block {
  return {
    ...makeDashboard(overrides),
    type: 'page',
    properties: { title: 'A page' },
    ...overrides,
  } as Block
}

function makeEntry(over?: Partial<WidgetLayoutEntry>): WidgetLayoutEntry {
  return {
    id: 'w-1',
    type: 'text',
    dataSourceId: null,
    x: 0,
    y: 0,
    w: 2,
    h: 2,
    config: { markdown: '' },
    ...over,
  }
}

function renderAt(path: string) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route path="/dashboard/:id" element={<DashboardView />} />
        <Route path="/" element={<div>Home</div>} />
      </Routes>
      <Toaster />
    </MemoryRouter>,
  )
}

describe('DashboardView (Story 3.1 base + Story 3.2 widget composition)', () => {
  beforeEach(() => {
    vi.useRealTimers()
    vi.mocked(getPage).mockReset()
    vi.mocked(updateBlock).mockReset()
    vi.mocked(getBlocksByIds).mockReset().mockResolvedValue([])
    vi.mocked(addWidget).mockReset()
    vi.mocked(removeWidget).mockReset()
    lastSubscriptionCallback = null
  })

  it('renders the dashboard title and the empty state grid', async () => {
    vi.mocked(getPage).mockResolvedValue(makeDashboard())
    renderAt('/dashboard/dash-1')

    await waitFor(() => {
      expect(screen.getByLabelText('Dashboard title')).toHaveValue('Home')
    })
    expect(
      screen.getByRole('region', { name: /empty dashboard/i }),
    ).toBeInTheDocument()
  })

  it('lets the title shrink so the header buttons stay on a phone screen', async () => {
    vi.mocked(getPage).mockResolvedValue(makeDashboard())
    renderAt('/dashboard/dash-1')
    const input = await screen.findByLabelText('Dashboard title')
    // A flex item keeps its content width unless `min-w-0` lifts it.
    expect(input).toHaveClass('min-w-0', 'flex-1', 'truncate')
  })

  it('header contains exactly one h1 (sr-only) for landmark navigation', async () => {
    vi.mocked(getPage).mockResolvedValue(makeDashboard())
    renderAt('/dashboard/dash-1')

    await waitFor(() => {
      expect(screen.getByLabelText('Dashboard title')).toBeInTheDocument()
    })
    const h1s = document.querySelectorAll('h1')
    expect(h1s.length).toBe(1)
  })

  it('"Add your first widget" CTA is now functional (Story 3.2)', async () => {
    vi.mocked(getPage).mockResolvedValue(makeDashboard())
    renderAt('/dashboard/dash-1')

    await waitFor(() => {
      expect(screen.getByLabelText('Dashboard title')).toBeInTheDocument()
    })
    const cta = screen.getByRole('button', { name: /add your first widget/i })
    expect(cta).not.toBeDisabled()
    expect(cta).not.toHaveAttribute('aria-disabled', 'true')
    expect(cta).toHaveAttribute('aria-describedby', 'add-widget-hint')
  })

  it('debounces title PATCH at 500ms — multiple keystrokes settle to a single call', async () => {
    vi.useFakeTimers()
    vi.mocked(getPage).mockResolvedValue(makeDashboard())
    vi.mocked(updateBlock).mockResolvedValue(
      makeDashboard({ properties: { title: 'Hub', layout: [] } }),
    )

    renderAt('/dashboard/dash-1')

    await vi.waitFor(() => {
      expect(screen.getByLabelText('Dashboard title')).toHaveValue('Home')
    })

    const input = screen.getByLabelText('Dashboard title') as HTMLInputElement
    fireEvent.change(input, { target: { value: 'H' } })
    fireEvent.change(input, { target: { value: 'Hu' } })
    fireEvent.change(input, { target: { value: 'Hub' } })

    expect(updateBlock).not.toHaveBeenCalled()

    vi.advanceTimersByTime(550)
    await vi.waitFor(() => {
      expect(updateBlock).toHaveBeenCalledTimes(1)
    })
    expect(updateBlock).toHaveBeenLastCalledWith('dash-1', { title: 'Hub' })

    vi.useRealTimers()
  })

  it('rolls back the title when the server refuses it', async () => {
    vi.useFakeTimers()
    vi.mocked(getPage).mockResolvedValue(makeDashboard())
    // A refusal (4xx) rolls back (the typed title is kept as a kept
    // version); a network failure would be retried.
    setKeptUser('u1')
    vi.mocked(updateBlock).mockRejectedValue(Object.assign(new Error('boom'), { status: 400 }))

    renderAt('/dashboard/dash-1')

    await vi.waitFor(() => {
      expect(screen.getByLabelText('Dashboard title')).toHaveValue('Home')
    })
    const input = screen.getByLabelText('Dashboard title') as HTMLInputElement
    fireEvent.change(input, { target: { value: 'Bad' } })

    vi.advanceTimersByTime(550)
    await vi.waitFor(() => {
      expect(updateBlock).toHaveBeenCalledTimes(1)
    })
    await vi.waitFor(() => {
      expect((screen.getByLabelText('Dashboard title') as HTMLInputElement).value).toBe(
        'Home',
      )
    })

    setKeptUser(null)
    vi.useRealTimers()
  })

  it('renders a back link when the URL points at a non-dashboard block', async () => {
    vi.mocked(getPage).mockResolvedValue(makePage())
    renderAt('/dashboard/dash-1')

    await waitFor(() => {
      expect(screen.getByText(/this is not a dashboard/i)).toBeInTheDocument()
    })
    expect(
      screen.getByRole('button', { name: /back to home/i }),
    ).toBeInTheDocument()
  })

  it('shows the loading state on first paint', async () => {
    let resolve!: (v: Block) => void
    vi.mocked(getPage).mockReturnValue(
      new Promise<Block>((r) => {
        resolve = r
      }),
    )
    renderAt('/dashboard/dash-1')

    expect(screen.getByText(/loading dashboard/i)).toBeInTheDocument()
    resolve(makeDashboard())
    await waitFor(() => {
      expect(screen.getByLabelText('Dashboard title')).toHaveValue('Home')
    })
  })

  it('keeps the current dashboard when a previous one loads late', async () => {
    const pending = new Map<string, (b: Block) => void>()
    vi.mocked(getPage).mockImplementation(
      (id: string) =>
        new Promise<Block>((r) => {
          pending.set(id, r)
        }),
    )
    function GoToB() {
      const navigate = useNavigate()
      return <button onClick={() => navigate('/dashboard/dash-b')}>go b</button>
    }
    render(
      <MemoryRouter initialEntries={['/dashboard/dash-a']}>
        <GoToB />
        <Routes>
          <Route path="/dashboard/:id" element={<DashboardView />} />
        </Routes>
      </MemoryRouter>,
    )
    await waitFor(() => expect(pending.has('dash-a')).toBe(true))
    fireEvent.click(screen.getByRole('button', { name: 'go b' }))
    await waitFor(() => expect(pending.has('dash-b')).toBe(true))

    // B answers first, A answers late.
    await act(async () => {
      pending.get('dash-b')!(
        makeDashboard({ id: 'dash-b', properties: { title: 'Kitchen', layout: [] } }),
      )
    })
    await act(async () => {
      pending.get('dash-a')!(
        makeDashboard({ id: 'dash-a', properties: { title: 'Office', layout: [] } }),
      )
    })

    expect(screen.getByLabelText('Dashboard title')).toHaveValue('Kitchen')
  })

  it('reads the id from the URL via useParams', async () => {
    vi.mocked(getPage).mockResolvedValue(makeDashboard({ id: 'other-dash' }))
    renderAt('/dashboard/other-dash')

    await waitFor(() => {
      expect(getPage).toHaveBeenCalledWith('other-dash')
    })
  })

  // ============================================================
  // Story 3.2 — widget composition wiring
  // ============================================================

  it('renders the "+ Widget" header button only when at least one entry exists', async () => {
    vi.mocked(getPage).mockResolvedValue(
      makeDashboard({
        properties: { title: 'Home', layout: [makeEntry()] },
      }),
    )
    renderAt('/dashboard/dash-1')
    await waitFor(() => {
      expect(screen.getByLabelText('Dashboard title')).toBeInTheDocument()
    })
    // Header CTA — distinct from the empty-state CTA. Accessible
    // name "Add widget" (vs. "Add your first widget").
    expect(screen.getByRole('button', { name: 'Add widget' })).toBeInTheDocument()
  })

  it('omits the "+ Widget" header button when the layout is empty', async () => {
    vi.mocked(getPage).mockResolvedValue(makeDashboard())
    renderAt('/dashboard/dash-1')
    await waitFor(() => {
      expect(screen.getByLabelText('Dashboard title')).toBeInTheDocument()
    })
    // Only the empty-state CTA should be present, not the header CTA.
    expect(screen.queryByRole('button', { name: 'Add widget' })).toBeNull()
    expect(
      screen.getByRole('button', { name: /add your first widget/i }),
    ).toBeInTheDocument()
  })

  it('refetches the dashboard when a realtime UPDATE event fires for our id', async () => {
    vi.mocked(getPage)
      .mockResolvedValueOnce(makeDashboard())
      .mockResolvedValueOnce(
        makeDashboard({ properties: { title: 'Home', layout: [makeEntry()] } }),
      )
    renderAt('/dashboard/dash-1')
    await waitFor(() => {
      expect(screen.getByLabelText('Dashboard title')).toBeInTheDocument()
    })
    expect(getPage).toHaveBeenCalledTimes(1)
    // Drive the subscription synchronously via the captured callback.
    expect(lastSubscriptionCallback).not.toBeNull()
    lastSubscriptionCallback?.({
      id: 'dash-1',
      eventType: 'UPDATE',
      blockType: 'dashboard',
      parentId: null,
      collectionId: null,
    })
    await waitFor(() => {
      expect(getPage).toHaveBeenCalledTimes(2)
    })
  })

  it('ignores realtime events for other dashboards', async () => {
    vi.mocked(getPage).mockResolvedValue(makeDashboard())
    renderAt('/dashboard/dash-1')
    await waitFor(() => {
      expect(screen.getByLabelText('Dashboard title')).toBeInTheDocument()
    })
    expect(lastSubscriptionCallback).not.toBeNull()
    lastSubscriptionCallback?.({
      id: 'other-dashboard',
      eventType: 'UPDATE',
      blockType: 'dashboard',
      parentId: null,
      collectionId: null,
    })
    // Only the initial getPage; no refetch.
    expect(getPage).toHaveBeenCalledTimes(1)
  })

  it('removeWidget success triggers a getPage refetch (NOT optimistic-only)', async () => {
    // Review patch (P21) — AC10.3 / AC13 specifically require that
    // `removeWidget` is followed by a fresh getPage of the dashboard
    // (so a concurrent realtime event re-adding the widget does not
    // race the optimistic remove). Verified by driving the flow
    // through the WidgetFrame's header menu → Remove.
    vi.mocked(getPage)
      .mockResolvedValueOnce(
        makeDashboard({
          properties: {
            title: 'Home',
            layout: [makeEntry({ id: 'w-rm', type: 'text' })],
          },
        }),
      )
      // After `removeWidget` settles, refetchDashboard fires getPage
      // a SECOND time and gets back a layout with the widget gone.
      .mockResolvedValueOnce(
        makeDashboard({ properties: { title: 'Home', layout: [] } }),
      )
    vi.mocked(removeWidget).mockResolvedValue(undefined)

    renderAt('/dashboard/dash-1')
    await waitFor(() => {
      expect(screen.getByLabelText('Dashboard title')).toBeInTheDocument()
    })
    // Initial getPage on mount.
    expect(getPage).toHaveBeenCalledTimes(1)

    // Open the widget's header menu (right-click) and click Remove.
    fireEvent.contextMenu(screen.getByText('Text').closest('header')!)
    fireEvent.click(await screen.findByRole('menuitem', { name: /remove widget/i }))

    // removeWidget is awaited; THEN refetchDashboard fires getPage.
    await waitFor(() => {
      expect(removeWidget).toHaveBeenCalledWith('dash-1', 'w-rm')
    })
    await waitFor(() => {
      expect(getPage).toHaveBeenCalledTimes(2)
    })
  })

  it('issues exactly one batched getBlocksByIds per visible-set change', async () => {
    vi.mocked(getPage).mockResolvedValue(
      makeDashboard({
        properties: {
          title: 'Home',
          layout: [
            makeEntry({ id: 'w1', type: 'list', dataSourceId: 'coll-a' }),
            makeEntry({ id: 'w2', type: 'metrics', dataSourceId: 'coll-a' }),
            makeEntry({ id: 'w3', type: 'calendar', dataSourceId: 'coll-b' }),
          ],
        },
      }),
    )
    vi.mocked(getBlocksByIds).mockResolvedValue([])
    renderAt('/dashboard/dash-1')
    await waitFor(() => {
      expect(getBlocksByIds).toHaveBeenCalledTimes(1)
    })
    // 3 widgets but only 2 distinct data sources — coll-a and coll-b.
    const ids = vi.mocked(getBlocksByIds).mock.calls[0][0] as string[]
    expect(ids.sort()).toEqual(['coll-a', 'coll-b'])
  })

  // ---- Story 3.4 additions ----

  describe('edit-mode (Story 3.4)', () => {
    it('clicking "Edit layout" enters edit-mode and shows the toolbar', async () => {
      vi.mocked(getPage).mockResolvedValue(
        makeDashboard({ properties: { title: 'Home', layout: [makeEntry()] } }),
      )
      renderAt('/dashboard/dash-1')
      await waitFor(() => {
        expect(screen.getByRole('button', { name: /edit layout/i })).toBeInTheDocument()
      })
      fireEvent.click(screen.getByRole('button', { name: /edit layout/i }))
      expect(screen.getByRole('toolbar', { name: /edit layout controls/i })).toBeInTheDocument()
      // The "+ Widget" trigger is hidden during edit-mode.
      expect(screen.queryByRole('button', { name: /add widget/i })).toBeNull()
    })

    it('Cancel exits edit-mode without firing patchLayout', async () => {
      const { patchLayout } = await import('@/lib/api')
      vi.mocked(patchLayout).mockReset()
      vi.mocked(getPage).mockResolvedValue(
        makeDashboard({ properties: { title: 'Home', layout: [makeEntry()] } }),
      )
      renderAt('/dashboard/dash-1')
      await waitFor(() => {
        expect(screen.getByRole('button', { name: /edit layout/i })).toBeInTheDocument()
      })
      fireEvent.click(screen.getByRole('button', { name: /edit layout/i }))
      fireEvent.click(screen.getByRole('button', { name: /cancel/i }))
      expect(vi.mocked(patchLayout)).not.toHaveBeenCalled()
      // Edit-mode is gone; the "Edit layout" trigger is back.
      expect(screen.getByRole('button', { name: /edit layout/i })).toBeInTheDocument()
    })

    it('Done sends patchLayout and applies the response', async () => {
      const { patchLayout } = await import('@/lib/api')
      vi.mocked(patchLayout).mockReset()
      const dashboard = makeDashboard({
        properties: { title: 'Home', layout: [makeEntry()] },
      })
      vi.mocked(getPage).mockResolvedValue(dashboard)
      const updated = makeDashboard({
        version: 2,
        properties: {
          title: 'Home',
          layout: [{ ...makeEntry(), x: 4, y: 2 }],
        },
      })
      vi.mocked(patchLayout).mockResolvedValue(updated)
      renderAt('/dashboard/dash-1')
      await waitFor(() => {
        expect(screen.getByRole('button', { name: /edit layout/i })).toBeInTheDocument()
      })
      fireEvent.click(screen.getByRole('button', { name: /edit layout/i }))
      fireEvent.click(screen.getByRole('button', { name: /done/i }))
      await waitFor(() => {
        expect(vi.mocked(patchLayout)).toHaveBeenCalledTimes(1)
      })
      // Body shape: dashboard id + array of geometry-only entries.
      const [dashId, widgets] = vi.mocked(patchLayout).mock.calls[0]
      expect(dashId).toBe('dash-1')
      expect(widgets).toEqual([{ id: 'w-1', x: 0, y: 0, w: 2, h: 2 }])
    })

    it('realtime UPDATE during edit-mode does NOT trigger refetch', async () => {
      vi.mocked(getPage).mockResolvedValue(
        makeDashboard({ properties: { title: 'Home', layout: [makeEntry()] } }),
      )
      renderAt('/dashboard/dash-1')
      await waitFor(() => {
        expect(screen.getByRole('button', { name: /edit layout/i })).toBeInTheDocument()
      })
      fireEvent.click(screen.getByRole('button', { name: /edit layout/i }))
      const initialCalls = vi.mocked(getPage).mock.calls.length
      lastSubscriptionCallback?.({
        id: 'dash-1',
        eventType: 'UPDATE',
        blockType: 'dashboard',
        parentId: null,
        collectionId: null,
      })
      // No new getPage call.
      expect(vi.mocked(getPage).mock.calls.length).toBe(initialCalls)
    })

    it('Done with VALIDATION_ERROR_WIDGET_NOT_FOUND exits edit-mode and refetches', async () => {
      const { patchLayout, ApiError } = await import('@/lib/api')
      vi.mocked(patchLayout).mockReset()
      vi.mocked(getPage).mockReset()
      vi.mocked(getPage).mockResolvedValue(
        makeDashboard({ properties: { title: 'Home', layout: [makeEntry()] } }),
      )
      vi.mocked(patchLayout).mockRejectedValue(
        new ApiError('Widget X not found in dashboard Y', 'VALIDATION_ERROR_WIDGET_NOT_FOUND'),
      )
      renderAt('/dashboard/dash-1')
      await waitFor(() => {
        expect(screen.getByRole('button', { name: /edit layout/i })).toBeInTheDocument()
      })
      const initialPageCalls = vi.mocked(getPage).mock.calls.length
      fireEvent.click(screen.getByRole('button', { name: /edit layout/i }))
      fireEvent.click(screen.getByRole('button', { name: /done/i }))
      await waitFor(() => {
        // Edit-mode flipped off — `Edit layout` trigger is back.
        expect(screen.getByRole('button', { name: /edit layout/i })).toBeInTheDocument()
      })
      // Refetch: at least one extra getPage call after the failure.
      expect(vi.mocked(getPage).mock.calls.length).toBeGreaterThan(initialPageCalls)
    })

    it('"Edit layout" button is hidden when no widgets exist', async () => {
      vi.mocked(getPage).mockResolvedValue(
        makeDashboard({ properties: { title: 'Home', layout: [] } }),
      )
      renderAt('/dashboard/dash-1')
      await waitFor(() => {
        // Empty-state CTA is rendered.
        expect(screen.getByText(/add your first widget/i)).toBeInTheDocument()
      })
      expect(screen.queryByRole('button', { name: /edit layout/i })).toBeNull()
    })
  })

  // ============================================================
  // Story 3.5 — multi-dashboard navigation (route-switch + per-route
  // title autosave isolation). The plumbing is the existing
  // `useEffect([id])` reset + the navigation-race guard at lines
  // 143-149 of DashboardView.tsx; these tests gate the contract so a
  // future refactor doesn't accidentally re-introduce stale state
  // across dashboards.
  // ============================================================

  describe('multi-dashboard navigation (Story 3.5)', () => {
    function NavTo({ to }: { to: string }) {
      // Tiny harness: a `<button>` rendered alongside DashboardView so
      // a fireEvent.click can drive `useNavigate` into a new path
      // without remounting the whole tree (i.e. exercises the real
      // `useEffect([id])` reset).
      const navigate = useNavigate()
      return (
        <button type="button" onClick={() => navigate(to)}>
          {`Go ${to}`}
        </button>
      )
    }

    function renderWithNav(initialPath: string, navToPath: string) {
      return render(
        <MemoryRouter initialEntries={[initialPath]}>
          <Routes>
            <Route
              path="/dashboard/:id"
              element={
                <>
                  <DashboardView />
                  <NavTo to={navToPath} />
                </>
              }
            />
            <Route path="/" element={<div>Home</div>} />
          </Routes>
          <Toaster />
        </MemoryRouter>,
      )
    }

    it('navigating /dashboard/A → /dashboard/B refetches and renders the new layout', async () => {
      vi.mocked(getPage).mockReset()
      vi.mocked(getPage).mockImplementation(async (id: string) => {
        if (id === 'dash-A') {
          return makeDashboard({
            id: 'dash-A',
            properties: { title: 'Alpha', layout: [] },
          })
        }
        return makeDashboard({
          id: 'dash-B',
          properties: { title: 'Beta', layout: [] },
        })
      })

      renderWithNav('/dashboard/dash-A', '/dashboard/dash-B')

      await waitFor(() => {
        expect(screen.getByLabelText('Dashboard title')).toHaveValue('Alpha')
      })
      expect(getPage).toHaveBeenCalledWith('dash-A')

      fireEvent.click(screen.getByText('Go /dashboard/dash-B'))

      await waitFor(() => {
        expect(screen.getByLabelText('Dashboard title')).toHaveValue('Beta')
      })
      expect(getPage).toHaveBeenCalledWith('dash-B')
    })

    it('title autosave fires per dashboard, not on cross-dashboard navigation', async () => {
      vi.useFakeTimers()
      vi.mocked(getPage).mockReset()
      vi.mocked(getPage).mockImplementation(async (id: string) => {
        if (id === 'dash-A') {
          return makeDashboard({
            id: 'dash-A',
            properties: { title: 'Alpha', layout: [] },
          })
        }
        return makeDashboard({
          id: 'dash-B',
          properties: { title: 'Beta', layout: [] },
        })
      })
      vi.mocked(updateBlock).mockReset()
      vi.mocked(updateBlock).mockImplementation(async (id, props) =>
        makeDashboard({
          id,
          properties: { title: (props as { title: string }).title, layout: [] },
        }),
      )

      renderWithNav('/dashboard/dash-A', '/dashboard/dash-B')

      await vi.waitFor(() => {
        expect(screen.getByLabelText('Dashboard title')).toHaveValue('Alpha')
      })

      // Type at dashboard A.
      fireEvent.change(screen.getByLabelText('Dashboard title'), {
        target: { value: 'Alpha edited' },
      })
      vi.advanceTimersByTime(550)
      await vi.waitFor(() => {
        expect(updateBlock).toHaveBeenCalledTimes(1)
      })
      expect(updateBlock).toHaveBeenLastCalledWith('dash-A', {
        title: 'Alpha edited',
      })

      // Switch to dashboard B (the navigate call doesn't replay timers,
      // but the existing race guard `block.id !== id` short-circuits any
      // queued debounce that would otherwise fire AFTER the route flip).
      fireEvent.click(screen.getByText('Go /dashboard/dash-B'))
      await vi.waitFor(() => {
        expect(screen.getByLabelText('Dashboard title')).toHaveValue('Beta')
      })

      // Type at dashboard B.
      fireEvent.change(screen.getByLabelText('Dashboard title'), {
        target: { value: 'Beta edited' },
      })
      vi.advanceTimersByTime(550)
      await vi.waitFor(() => {
        expect(updateBlock).toHaveBeenCalledTimes(2)
      })
      expect(updateBlock).toHaveBeenLastCalledWith('dash-B', {
        title: 'Beta edited',
      })

      // Critical: we must NOT have a third call (which would mean the
      // per-route guard let the dash-A debounce leak into dash-B).
      const calls = vi.mocked(updateBlock).mock.calls
      expect(calls).toHaveLength(2)
      expect(calls[0]?.[0]).toBe('dash-A')
      expect(calls[1]?.[0]).toBe('dash-B')

      vi.useRealTimers()
    })
  })

  // ============================================================
  // Story 3.6 — wall mode: additive `wallMode` prop, default false.
  // When true: title input → static h1; + Widget / Edit layout
  // suppressed; focusTitle effect short-circuited; title autosave
  // short-circuited.
  // ============================================================

  describe('wall mode (Story 3.6)', () => {
    function renderWallAt(path: string) {
      return render(
        <MemoryRouter initialEntries={[path]}>
          <Routes>
            <Route
              path="/dashboard/:id"
              element={<DashboardView wallMode />}
            />
          </Routes>
          <Toaster />
        </MemoryRouter>,
      )
    }

    it('wallMode hides the title input and renders a static h1 instead', async () => {
      vi.mocked(getPage).mockResolvedValue(
        makeDashboard({ properties: { title: 'Wall Home', layout: [] } }),
      )
      renderWallAt('/dashboard/dash-1')

      await waitFor(() => {
        expect(
          screen.getByRole('heading', { level: 1, name: /wall home/i }),
        ).toBeInTheDocument()
      })
      expect(
        screen.queryByLabelText(/dashboard title/i),
      ).not.toBeInTheDocument()
    })

    it('wallMode hides the + Widget button', async () => {
      // The + Widget button only renders when entries.length > 0; use
      // a layout with one widget so the button would otherwise appear
      // in standard mode.
      vi.mocked(getPage).mockResolvedValue(
        makeDashboard({
          properties: {
            title: 'Wall',
            layout: [makeEntry({ id: 'w-1', type: 'text' })],
          },
        }),
      )
      renderWallAt('/dashboard/dash-1')
      await waitFor(() => {
        expect(
          screen.getByRole('heading', { level: 1, name: /wall/i }),
        ).toBeInTheDocument()
      })
      expect(
        screen.queryByRole('button', { name: /add widget/i }),
      ).not.toBeInTheDocument()
    })

    it('wallMode hides the Edit layout button', async () => {
      vi.mocked(getPage).mockResolvedValue(
        makeDashboard({
          properties: {
            title: 'Wall',
            layout: [makeEntry({ id: 'w-1', type: 'text' })],
          },
        }),
      )
      renderWallAt('/dashboard/dash-1')
      await waitFor(() => {
        expect(
          screen.getByRole('heading', { level: 1, name: /wall/i }),
        ).toBeInTheDocument()
      })
      expect(
        screen.queryByRole('button', { name: /edit layout/i }),
      ).not.toBeInTheDocument()
    })

    it('wallMode skips the focusTitle effect (no input to focus)', async () => {
      vi.mocked(getPage).mockResolvedValue(makeDashboard())
      render(
        <MemoryRouter
          initialEntries={[
            { pathname: '/dashboard/dash-1', state: { focusTitle: true } },
          ]}
        >
          <Routes>
            <Route
              path="/dashboard/:id"
              element={<DashboardView wallMode />}
            />
          </Routes>
          <Toaster />
        </MemoryRouter>,
      )

      await waitFor(() => {
        // makeDashboard() defaults to title "Home"; assert by level 1
        // heading presence rather than name regex (the title differs
        // across the wallMode test cases).
        expect(screen.getByRole('heading', { level: 1 })).toBeInTheDocument()
      })
      // No input is rendered, so document.activeElement is the body.
      expect(document.activeElement).not.toBeInstanceOf(HTMLInputElement)
    })

    it('wallMode skips title autosave', async () => {
      vi.useFakeTimers()
      vi.mocked(getPage).mockResolvedValue(
        makeDashboard({ properties: { title: 'Wall', layout: [] } }),
      )
      renderWallAt('/dashboard/dash-1')

      await vi.waitFor(() => {
        expect(
          screen.getByRole('heading', { level: 1, name: /wall/i }),
        ).toBeInTheDocument()
      })

      // No interaction surface to type on; advance the debounce timer
      // and assert updateBlock is never called.
      vi.advanceTimersByTime(2_000)
      expect(updateBlock).not.toHaveBeenCalled()

      vi.useRealTimers()
    })
  })
})
