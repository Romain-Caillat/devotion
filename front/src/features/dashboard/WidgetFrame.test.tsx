import { afterEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { DndContext } from '@dnd-kit/core'
import { MemoryRouter } from 'react-router'
import { Toaster } from 'sonner'
import { WidgetFrame } from './WidgetFrame'
import type { Block, WidgetLayoutEntry } from '@/lib/types'
import type { BlockChangeEvent } from '@/lib/useBlockChangeSubscription'

vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: (cb: (event: BlockChangeEvent) => void) => {
    // no-op for WidgetFrame tests; the body is a stand-alone widget
    // we exercise here, not its subscription path. Reference the
    // callback to satisfy `no-unused-vars`.
    void cb
  },
}))

vi.mock('@/lib/api', () => ({
  removeWidget: vi.fn(),
  addWidget: vi.fn(),
  patchWidget: vi.fn(),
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

import { addWidget, removeWidget } from '@/lib/api'

function withRouter(node: React.ReactNode) {
  return <MemoryRouter>{node}</MemoryRouter>
}

/** Story 3.4 — WidgetFrame in edit-mode calls `useDraggable`, which
 * needs a `<DndContext>` ancestor. The non-edit-mode tests above don't
 * need this since `disabled: true` short-circuits the hook. */
function withDndAndRouter(node: React.ReactNode) {
  return (
    <MemoryRouter>
      <DndContext>{node}</DndContext>
    </MemoryRouter>
  )
}

afterEach(() => vi.clearAllMocks())

/** `platform/unify-item-menus` — the widget menu opens from the header. */
function widgetHeader(title: string) {
  return screen.getByRole('heading', { name: title }).closest('header') as HTMLElement
}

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

function listEntry(over?: Partial<WidgetLayoutEntry>): WidgetLayoutEntry {
  return {
    id: 'w-1',
    type: 'list',
    dataSourceId: 'coll-1',
    x: 0,
    y: 0,
    w: 2,
    h: 3,
    config: {},
    ...over,
  }
}

function textEntry(over?: Partial<WidgetLayoutEntry>): WidgetLayoutEntry {
  return {
    id: 'w-text',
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

describe('WidgetFrame (Story 3.2)', () => {
  it('renders the kind label + the resolved data source title', () => {
    render(
      withRouter(
        <WidgetFrame
          entry={listEntry()}
          dataSource={collection}
          dashboardId="dash-1"
        />,
      ),
    )
    expect(screen.getByRole('region', { name: /list of tasks/i })).toBeInTheDocument()
  })

  it('is titled by its database, which it opens, or by the heading its note starts with', () => {
    const { rerender } = render(
      withRouter(<WidgetFrame entry={listEntry()} dataSource={collection} dashboardId="dash-1" />),
    )
    expect(screen.getByRole('link', { name: 'Tasks' })).toHaveAttribute('href', '/database/coll-1')
    const note = (markdown: string) =>
      rerender(
        withRouter(<WidgetFrame entry={textEntry({ config: { markdown } })} dataSource={null} dashboardId="dash-1" />),
      )
    note('# Groceries\n\nMilk')
    expect(screen.getAllByText('Groceries')).toHaveLength(1)
    expect(widgetHeader('Groceries')).toContainElement(screen.getByText('Groceries'))
    note('# Groceries')
    expect(widgetHeader('Text')).toBeInTheDocument()
  })

  it('waits for a database not read yet, and offers to try again when it could not be', () => {
    const onRetrySource = vi.fn()
    const frame = (retry?: () => void) =>
      withRouter(
        <WidgetFrame entry={listEntry()} dataSource={undefined} onRetrySource={retry} dashboardId="dash-1" />,
      )
    const { rerender } = render(frame())
    expect(screen.queryByText(/not found/i)).toBeNull()
    rerender(frame(onRetrySource))
    expect(screen.getByRole('alert')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: /retry/i }))
    expect(onRetrySource).toHaveBeenCalledOnce()
  })

  it('right-click on the header shows "Configure" + "Remove" for non-Text', async () => {
    render(
      withRouter(
        <WidgetFrame
          entry={listEntry()}
          dataSource={collection}
          dashboardId="dash-1"
        />,
      ),
    )
    fireEvent.contextMenu(widgetHeader('Tasks'))
    await waitFor(() => {
      expect(
        screen.getByRole('menuitem', { name: /configure widget/i }),
      ).toBeInTheDocument()
    })
    expect(
      screen.getByRole('menuitem', { name: /remove widget/i }),
    ).toBeInTheDocument()
  })

  it('shows "Configure" + "Remove" for Text widgets (Story 3.3 — single umbrella entry)', async () => {
    render(
      withRouter(
        <WidgetFrame
          entry={textEntry()}
          dataSource={null}
          dashboardId="dash-1"
        />,
      ),
    )
    fireEvent.contextMenu(widgetHeader('Text'))
    await waitFor(() => {
      expect(
        screen.getByRole('menuitem', { name: /remove widget/i }),
      ).toBeInTheDocument()
    })
    expect(
      screen.getByRole('menuitem', { name: /configure widget/i }),
    ).toBeInTheDocument()
  })

  it('"Configure" from the header menu opens the config dialog and keeps focus in it', async () => {
    render(
      withRouter(
        <WidgetFrame entry={textEntry()} dataSource={null} dashboardId="dash-1" />,
      ),
    )
    fireEvent.contextMenu(widgetHeader('Text'))
    fireEvent.click(await screen.findByRole('menuitem', { name: /configure widget/i }))
    const dialog = await screen.findByRole('dialog')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    await waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true))
  })

  it('"Remove" calls removeWidget and shows the Undo toast', async () => {
    vi.mocked(removeWidget).mockResolvedValue(undefined)
    const onRemoved = vi.fn()
    render(
      withRouter(
        <>
          <WidgetFrame
            entry={listEntry()}
            dataSource={collection}
            dashboardId="dash-1"
            onRemoved={onRemoved}
          />
          <Toaster />
        </>,
      ),
    )
    // Keyboard path: Shift+F10 anywhere on the header.
    fireEvent.keyDown(screen.getByRole('link', { name: 'Tasks' }), { key: 'F10', shiftKey: true })
    fireEvent.click(await screen.findByRole('menuitem', { name: /remove widget/i }))
    await waitFor(() => {
      expect(removeWidget).toHaveBeenCalledWith('dash-1', 'w-1')
    })
    await waitFor(() => {
      expect(onRemoved).toHaveBeenCalled()
    })
    await waitFor(() => {
      expect(screen.getByText(/widget removed/i)).toBeInTheDocument()
    })
    // Undo puts it back where it was, as it was.
    vi.mocked(addWidget).mockResolvedValue(collection)
    fireEvent.click(screen.getByRole('button', { name: 'Undo' }))
    const { type, dataSourceId, config, x, y, w, h } = listEntry()
    expect(addWidget).toHaveBeenCalledWith('dash-1', { type, dataSourceId, config, spot: { x, y, w, h } })
  })

  it('halves on a phone only a live panel that comes down to one number', () => {
    for (const [panel, w, halved] of [
      ['jellyfin', 1, 'glance'],
      ['jellyfin', 2, ''],
      ['services', 1, ''],
    ] as const) {
      const entry = listEntry({ type: 'live', dataSourceId: null, w, config: { panel } })
      const { container, unmount } = render(
        withRouter(<WidgetFrame entry={entry} dataSource={null} dashboardId="dash-1" readOnly />),
      )
      expect(container.querySelector('[data-widget-frame]')).toHaveAttribute('data-widget-frame', halved)
      unmount()
    }
  })

  it('frame wrapper applies inline contain: layout paint', () => {
    const { container } = render(
      withRouter(
        <WidgetFrame
          entry={listEntry()}
          dataSource={collection}
          dashboardId="dash-1"
        />,
      ),
    )
    const region = container.querySelector('[role="region"]') as HTMLElement
    expect(region.style.contain).toBe('layout paint')
  })

  // ---- Story 3.3 additions ----

  it('dispatches the body slot on entry.type — Text renders the empty-state copy', () => {
    render(
      withRouter(
        <WidgetFrame
          entry={textEntry()}
          dataSource={null}
          dashboardId="dash-1"
        />,
      ),
    )
    // TextWidgetBody empty-state copy.
    expect(screen.getByText(/menu above/i)).toBeInTheDocument()
    expect(screen.getByText(/configure/i)).toBeInTheDocument()
    // The Story 3.2 "Configured" placeholder must be gone.
    expect(screen.queryByText('Configured')).toBeNull()
  })

  it('honours per-type geometry — Metrics 1×2 → gridColumn span 3, Calendar 4×4 → span 12', () => {
    // Story 3.4 — WidgetFrame now sets explicit `gridColumnStart` /
    // `gridColumnEnd` (and `gridRowStart` / `gridRowEnd`) so x / y
    // position the widget on the grid; the span is the second half of
    // each pair.
    const metricsEntry: WidgetLayoutEntry = {
      id: 'w-met',
      type: 'metrics',
      dataSourceId: 'coll-1',
      x: 0,
      y: 0,
      w: 1,
      h: 2,
      config: { aggregate: 'count', property: null },
    }
    const { container, rerender } = render(
      withRouter(
        <WidgetFrame
          entry={metricsEntry}
          dataSource={collection}
          dashboardId="dash-1"
        />,
      ),
    )
    const metricsRegion = container.querySelector('[role="region"]') as HTMLElement
    expect(metricsRegion.style.gridColumnStart).toBe('1')
    expect(metricsRegion.style.gridColumnEnd).toBe('span 3')
    expect(metricsRegion.style.gridRowStart).toBe('1')
    expect(metricsRegion.style.gridRowEnd).toBe('span 2')

    const calendarEntry: WidgetLayoutEntry = {
      id: 'w-cal',
      type: 'calendar',
      dataSourceId: 'coll-1',
      x: 0,
      y: 0,
      w: 4,
      h: 4,
      config: { dateProperty: null },
    }
    rerender(
      withRouter(
        <WidgetFrame
          entry={calendarEntry}
          dataSource={collection}
          dashboardId="dash-1"
        />,
      ),
    )
    const calendarRegion = container.querySelector('[role="region"]') as HTMLElement
    expect(calendarRegion.style.gridColumnStart).toBe('1')
    expect(calendarRegion.style.gridColumnEnd).toBe('span 12')
    expect(calendarRegion.style.gridRowStart).toBe('1')
    expect(calendarRegion.style.gridRowEnd).toBe('span 4')
  })

  // ---- Story 3.4 additions ----

  describe('edit-mode', () => {
    function metricsAt(x: number, y: number, w = 1, h = 2): WidgetLayoutEntry {
      return {
        id: 'w-met',
        type: 'metrics',
        dataSourceId: 'coll-1',
        x,
        y,
        w,
        h,
        config: { aggregate: 'count', property: null },
      }
    }

    it('renders the resize handle and turns the header menu OFF when editMode=true', () => {
      render(
        withDndAndRouter(
          <WidgetFrame
            entry={metricsAt(0, 0)}
            dataSource={collection}
            dashboardId="dash-1"
            editMode
          />,
        ),
      )
      expect(screen.getByRole('button', { name: /resize widget/i })).toBeInTheDocument()
      const header = widgetHeader('Tasks')
      expect(screen.queryByRole('button', { name: /widget options/i })).toBeNull()
      fireEvent.contextMenu(header)
      expect(screen.queryByRole('menuitem', { name: /configure widget/i })).toBeNull()
    })

    it('opens the menu from the "..." button, with NO resize handle, when editMode=false', async () => {
      render(
        withRouter(
          <WidgetFrame
            entry={metricsAt(0, 0)}
            dataSource={collection}
            dashboardId="dash-1"
          />,
        ),
      )
      expect(screen.queryByRole('button', { name: /resize widget/i })).toBeNull()
      const button = screen.getByRole('button', { name: /widget options/i })
      fireEvent.click(button)
      fireEvent.keyDown(await screen.findByRole('menuitem', { name: /configure widget/i }), { key: 'Escape' })
      await waitFor(() => expect(button).toHaveFocus())
    })

    it('body wrapper sets aria-hidden + pointer-events:none in edit-mode', () => {
      const { container } = render(
        withDndAndRouter(
          <WidgetFrame
            entry={metricsAt(0, 0)}
            dataSource={collection}
            dashboardId="dash-1"
            editMode
          />,
        ),
      )
      // The body wrapper is the only `<div>` carrying both aria-hidden
      // AND the `pointer-events-none` class — child elements (icons,
      // skeletons) may set their own `aria-hidden` so the joint
      // selector disambiguates.
      const body = container.querySelector('div.pointer-events-none')
      expect(body).not.toBeNull()
      expect(body!.getAttribute('aria-hidden')).toBe('true')
    })

    it('region is tabIndex=0 in edit-mode and has positional aria-label', () => {
      const { container } = render(
        withDndAndRouter(
          <WidgetFrame
            entry={metricsAt(2, 1, 2, 2)}
            dataSource={collection}
            dashboardId="dash-1"
            editMode
          />,
        ),
      )
      const region = container.querySelector('[role="region"]') as HTMLElement
      expect(region.getAttribute('tabindex')).toBe('0')
      // 1-indexed for screen readers + clearer column/row narration.
      expect(region.getAttribute('aria-label')).toMatch(/column 3 row 2/)
      expect(region.getAttribute('aria-label')).toMatch(/6 columns wide 2 rows tall/)
    })

    it('ArrowRight on a focused widget calls onGeometryChange with x+1', () => {
      const onGeo = vi.fn()
      const { container } = render(
        withDndAndRouter(
          <WidgetFrame
            entry={metricsAt(2, 0, 1, 2)}
            dataSource={collection}
            dashboardId="dash-1"
            editMode
            onGeometryChange={onGeo}
          />,
        ),
      )
      const region = container.querySelector('[role="region"]') as HTMLElement
      fireEvent.keyDown(region, { key: 'ArrowRight' })
      expect(onGeo).toHaveBeenCalledWith('w-met', { x: 3, y: 0, w: 1, h: 2 })
    })

    it('ArrowDown on a focused widget calls onGeometryChange with y+1', () => {
      const onGeo = vi.fn()
      const { container } = render(
        withDndAndRouter(
          <WidgetFrame
            entry={metricsAt(2, 0, 1, 2)}
            dataSource={collection}
            dashboardId="dash-1"
            editMode
            onGeometryChange={onGeo}
          />,
        ),
      )
      const region = container.querySelector('[role="region"]') as HTMLElement
      fireEvent.keyDown(region, { key: 'ArrowDown' })
      expect(onGeo).toHaveBeenCalledWith('w-met', { x: 2, y: 1, w: 1, h: 2 })
    })

    it('Shift+ArrowRight resizes w+1 (clamped to 4)', () => {
      const onGeo = vi.fn()
      const { container } = render(
        withDndAndRouter(
          <WidgetFrame
            entry={metricsAt(0, 0, 4, 2)}
            dataSource={collection}
            dashboardId="dash-1"
            editMode
            onGeometryChange={onGeo}
          />,
        ),
      )
      const region = container.querySelector('[role="region"]') as HTMLElement
      fireEvent.keyDown(region, { key: 'ArrowRight', shiftKey: true })
      // Already at w=4 → no change → no callback (clamp early-returns).
      expect(onGeo).not.toHaveBeenCalled()
    })

    it('arrows on the focused resize handle resize without Shift', () => {
      const onGeometryChange = vi.fn()
      render(
        withDndAndRouter(
          <WidgetFrame
            entry={metricsAt(0, 0)}
            dataSource={collection}
            dashboardId="dash-1"
            editMode
            onGeometryChange={onGeometryChange}
          />,
        ),
      )
      const { w, h } = metricsAt(0, 0)
      fireEvent.keyDown(screen.getByRole('button', { name: /resize widget/i }), {
        key: 'ArrowRight',
      })
      expect(onGeometryChange).toHaveBeenCalledExactlyOnceWith(metricsAt(0, 0).id, { x: 0, y: 0, w: w + 1, h })
    })

    it('ArrowRight at max position (clamp) does not fire onGeometryChange', () => {
      const onGeo = vi.fn()
      // x=10 with w=2 → 10 + 6 = 16 — invalid pre-3.4. With the
      // corrected `x + w*3 ≤ 12` rule, max x at w=2 is 6. Use that.
      const { container } = render(
        withDndAndRouter(
          <WidgetFrame
            entry={metricsAt(6, 0, 2, 2)}
            dataSource={collection}
            dashboardId="dash-1"
            editMode
            onGeometryChange={onGeo}
          />,
        ),
      )
      const region = container.querySelector('[role="region"]') as HTMLElement
      fireEvent.keyDown(region, { key: 'ArrowRight' })
      expect(onGeo).not.toHaveBeenCalled()
    })

    it('Shift+ArrowLeft on w=1 does not fire onGeometryChange (clamp at 1)', () => {
      const onGeo = vi.fn()
      const { container } = render(
        withDndAndRouter(
          <WidgetFrame
            entry={metricsAt(0, 0, 1, 2)}
            dataSource={collection}
            dashboardId="dash-1"
            editMode
            onGeometryChange={onGeo}
          />,
        ),
      )
      const region = container.querySelector('[role="region"]') as HTMLElement
      fireEvent.keyDown(region, { key: 'ArrowLeft', shiftKey: true })
      expect(onGeo).not.toHaveBeenCalled()
    })

    it('Escape blurs the widget but does not call onGeometryChange', () => {
      const onGeo = vi.fn()
      const { container } = render(
        withDndAndRouter(
          <WidgetFrame
            entry={metricsAt(0, 0)}
            dataSource={collection}
            dashboardId="dash-1"
            editMode
            onGeometryChange={onGeo}
          />,
        ),
      )
      const region = container.querySelector('[role="region"]') as HTMLElement
      region.focus()
      expect(document.activeElement).toBe(region)
      fireEvent.keyDown(region, { key: 'Escape' })
      expect(onGeo).not.toHaveBeenCalled()
      expect(document.activeElement).not.toBe(region)
    })
  })

  describe('wall mode (Story 3.6)', () => {
    it('turns the header menu off when wallMode is true', () => {
      // Use a metrics widget so the body's listFilteredCollectionEntries
      // mock is enough (no extra navigation surface to interfere).
      const entry: WidgetLayoutEntry = {
        id: 'w-wall',
        type: 'metrics',
        dataSourceId: 'coll-1',
        x: 0,
        y: 0,
        w: 1,
        h: 2,
        config: { aggregate: 'count', property: null },
      }
      render(
        withRouter(
          <WidgetFrame
            entry={entry}
            dataSource={collection}
            dashboardId="dash-1"
            wallMode
          />,
        ),
      )
      const header = widgetHeader('Tasks')
      expect(screen.queryByRole('button', { name: /widget options/i })).toBeNull()
      fireEvent.contextMenu(header)
      expect(screen.queryByRole('menuitem', { name: /remove widget/i })).toBeNull()
    })
  })
})
