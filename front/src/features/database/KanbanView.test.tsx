import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, it, expect, vi, beforeEach } from 'vitest'
import axe from 'axe-core'
import { MemoryRouter } from 'react-router'
import { Toaster } from 'sonner'
import { KanbanView } from './KanbanView'
import type { Block, SelectOption } from '@/lib/types'
import { stubViewport } from '@/test-fixtures'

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
  updateViewConfig: vi.fn(),
  deleteBlock: vi.fn(async () => undefined),
  duplicatePage: vi.fn(),
}))

// Records every drop target the board registers, so a test can check
// which elements accept a held card.
const droppableIds = vi.hoisted(() => new Set<string>())
vi.mock('@dnd-kit/core', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@dnd-kit/core')>()
  return {
    ...actual,
    useDroppable: (args: Parameters<typeof actual.useDroppable>[0]) => {
      if (!args.disabled) droppableIds.add(String(args.id))
      return actual.useDroppable(args)
    },
  }
})

vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: vi.fn(),
}))

import {
  createEntry,
  deleteBlock,
  listFilteredCollectionEntries,
  updateEntryValues,
  updateViewConfig,
} from '@/lib/api'

const OPT_TODO: SelectOption = {
  id: '00000000-0000-0000-0000-000000000001',
  name: 'To do',
  color: 'gray',
}
const OPT_DONE: SelectOption = {
  id: '00000000-0000-0000-0000-000000000002',
  name: 'Done',
  color: 'green',
}

function makeCollection(options: SelectOption[] = [OPT_TODO, OPT_DONE]): Block {
  return {
    id: 'collection-uuid-1',
    type: 'collection',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: {
      title: 'Tasks',
      schema: [
        { name: 'Title', type: 'text' },
        { name: 'Status', type: 'select', options },
      ],
    },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-13T00:00:00Z',
    updatedAt: '2026-04-13T00:00:00Z',
  }
}

function makeView(properties: Record<string, unknown> = {}): Block {
  return {
    id: 'view-uuid-1',
    type: 'collection-view',
    parentId: 'collection-uuid-1',
    sortOrder: 0,
    version: 1,
    properties: { viewType: 'kanban', ...properties },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-13T00:00:00Z',
    updatedAt: '2026-04-13T00:00:00Z',
  }
}

function makeEntry(id: string, title: string, values: Record<string, unknown>): Block {
  return {
    id,
    type: 'page',
    parentId: 'collection-uuid-1',
    sortOrder: 0,
    version: 1,
    properties: { title, values },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-13T00:00:00Z',
    updatedAt: '2026-04-13T00:00:00Z',
  }
}

function withRouter(ui: React.ReactElement) {
  return (
    <MemoryRouter>
      <main>{ui}</main>
      <Toaster />
    </MemoryRouter>
  )
}

beforeEach(() => {
  vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
  vi.mocked(updateViewConfig).mockResolvedValue(makeView())
  vi.mocked(createEntry).mockReset()
  vi.mocked(updateEntryValues).mockReset()
})

describe('KanbanView', () => {
  it('renders one column per option, hiding the empty "(no value)" column', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
    render(
      withRouter(
        <KanbanView collection={makeCollection()} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />,
      ),
    )
    await waitFor(() => expect(screen.getByText('To do')).toBeInTheDocument())
    expect(screen.getByText('Done')).toBeInTheDocument()
    // Audit 2026-04-25 MEDIUM-14: with no orphan entries, the
    // "(no value)" column is suppressed to declutter.
    expect(screen.queryByText('(no value)')).not.toBeInTheDocument()
  })

  it('groups entries into the matching column by Select value', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Buy milk', { Status: 'To do' }),
      makeEntry('e2', 'Ship feature', { Status: 'Done' }),
      makeEntry('e3', 'Orphan entry', {}),
    ])
    render(
      withRouter(
        <KanbanView collection={makeCollection()} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />,
      ),
    )
    await waitFor(() => expect(screen.getByText('Buy milk')).toBeInTheDocument())
    expect(screen.getByText('Ship feature')).toBeInTheDocument()
    expect(screen.getByText('Orphan entry')).toBeInTheDocument()
  })

  it('hides a column from its header menu and shows it again from the toolbar (polish-columns)', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Buy milk', { Status: 'To do' }),
      makeEntry('e2', 'Ship feature', { Status: 'Done' }),
    ])
    vi.mocked(updateViewConfig).mockClear()
    render(
      withRouter(
        <KanbanView collection={makeCollection()} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />,
      ),
    )
    await screen.findByText('Ship feature')
    fireEvent.contextMenu(screen.getByText('Done'))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Hide column' }))

    await waitFor(() => expect(screen.queryByText('Ship feature')).toBeNull())
    expect(screen.getByText('Buy milk')).toBeInTheDocument()
    await waitFor(() =>
      expect(vi.mocked(updateViewConfig).mock.lastCall?.[1].hiddenOptions).toEqual([OPT_DONE.id]),
    )

    fireEvent.click(screen.getByRole('button', { name: '1 hidden column' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Show Done' }))
    expect(await screen.findByText('Ship feature')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: '1 hidden column' })).toBeNull()
    await waitFor(() =>
      expect(vi.mocked(updateViewConfig).mock.lastCall?.[1].hiddenOptions).toEqual([]),
    )
  })

  it('a view that hides every column still offers to show them', async () => {
    render(
      withRouter(
        <KanbanView
          collection={makeCollection()}
          viewBlock={makeView({ groupBy: 'Status', hiddenOptions: [OPT_TODO.id, OPT_DONE.id] })}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    fireEvent.click(await screen.findByRole('button', { name: '2 hidden columns' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Show all' }))
    expect(await screen.findByText('To do')).toBeInTheDocument()
    expect(screen.getByText('Done')).toBeInTheDocument()
  })

  it('renders orphan bucket for a value that no longer matches any option', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Legacy', { Status: 'Old' }),
    ])
    render(
      withRouter(
        <KanbanView collection={makeCollection()} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />,
      ),
    )
    await waitFor(() => expect(screen.getByText('Legacy')).toBeInTheDocument())
    expect(screen.getByText('(orphan: Old)')).toBeInTheDocument()
  })

  it('shows the empty state when the schema has no Select property', async () => {
    const col: Block = {
      ...makeCollection(),
      properties: {
        title: 'No select',
        schema: [{ name: 'Title', type: 'text' }],
      },
    }
    render(withRouter(<KanbanView collection={col} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />))
    await waitFor(() =>
      expect(screen.getByText(/Kanban needs a Select column/i)).toBeInTheDocument(),
    )
  })

  it('shows the column picker when multiple Select columns exist and groupBy is unset', async () => {
    const col: Block = {
      ...makeCollection(),
      properties: {
        title: 'Multi-select',
        schema: [
          { name: 'Title', type: 'text' },
          { name: 'Status', type: 'select', options: [OPT_TODO] },
          { name: 'Priority', type: 'select', options: [OPT_DONE] },
        ],
      },
    }
    render(withRouter(<KanbanView collection={col} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />))
    // Story 2.5 review M2 — picker is now a Popover; the trigger
    // button "Choose a column" is rendered inline. The popover content
    // (with the Select-property buttons) is opened by default on
    // mount, which surfaces a `role="region"` Popup with the choices.
    await waitFor(() =>
      expect(
        screen.getByRole('button', { name: /Choose a column property/i }),
      ).toBeInTheDocument(),
    )
  })

  it('renders the Kanban board with a region role and live region (AC11/AC13)', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([])
    render(
      withRouter(
        <KanbanView collection={makeCollection()} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />,
      ),
    )
    await waitFor(() =>
      expect(screen.getByRole('region', { name: /Kanban board/i })).toBeInTheDocument(),
    )
    // Live region: at least one polite-status node lives inside the
    // board (we set one explicitly; @dnd-kit may add its own assertive
    // one alongside, hence getAllByRole).
    expect(screen.getAllByRole('status').length).toBeGreaterThan(0)
  })

  it('passes axe-core with the board rendered (AC11/AC13)', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Buy milk', { Status: 'To do' }),
    ])
    render(
      withRouter(
        <KanbanView collection={makeCollection()} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />,
      ),
    )
    await waitFor(() => expect(screen.getByText('Buy milk')).toBeInTheDocument())
    const results = await axe.run({
      include: [['body']],
      exclude: [['[data-base-ui-focus-guard]']],
    } as unknown as string)
    expect(results.violations).toEqual([])
  })
})

// platform/adapt-mobile-layout — phone board.
describe('KanbanView on a phone', () => {
  let restore: () => void
  beforeEach(() => {
    restore = stubViewport(true)
  })
  afterEach(() => restore())

  it('names every column with its count and jumps to one on tap', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Buy milk', { Status: 'To do' }),
      makeEntry('e2', 'Pay rent', { Status: 'To do' }),
      makeEntry('e3', 'File taxes', { Status: 'Done' }),
      makeEntry('e4', 'Loose end', {}),
    ])
    const scrollIntoView = vi.fn()
    Element.prototype.scrollIntoView = scrollIntoView
    try {
      render(
        withRouter(
          <KanbanView
            collection={makeCollection()}
            viewBlock={makeView()}
            onCollectionUpdated={vi.fn()}
          />,
        ),
      )
      const tabs = await screen.findByRole('group', { name: 'Kanban columns' })
      await within(tabs).findByRole('button', { name: 'To do, 2 cards' })
      expect(within(tabs).getByRole('button', { name: 'Done, 1 card' })).toBeInTheDocument()
      expect(within(tabs).getByRole('button', { name: '(no value), 1 card' })).toBeInTheDocument()
      expect(within(tabs).getByRole('button', { name: 'To do, 2 cards' })).toHaveAttribute(
        'aria-pressed',
        'true',
      )

      fireEvent.click(within(tabs).getByRole('button', { name: 'Done, 1 card' }))
      expect(within(tabs).getByRole('button', { name: 'Done, 1 card' })).toHaveAttribute(
        'aria-pressed',
        'true',
      )
      expect(scrollIntoView).toHaveBeenCalledTimes(1)
      // The columns snap one at a time.
      expect(screen.getByText('File taxes').closest('[data-kanban-column]')?.className).toContain(
        'snap-start',
      )
    } finally {
      delete (Element.prototype as { scrollIntoView?: unknown }).scrollIntoView
    }
  })

  it('does not let a held card be dropped on a column tab', async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Buy milk', { Status: 'To do' }),
      makeEntry('e3', 'File taxes', { Status: 'Done' }),
    ])
    droppableIds.clear()
    render(
      withRouter(
        <KanbanView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    const tabs = await screen.findByRole('group', { name: 'Kanban columns' })
    await within(tabs).findByRole('button', { name: 'Done, 1 card' })
    // The columns themselves still accept a card (long press, then carry).
    expect(droppableIds).toContain(`col-${OPT_TODO.id}`)
    expect(droppableIds).toContain(`col-${OPT_DONE.id}`)
    expect([...droppableIds].filter((id) => id.startsWith('tab-'))).toEqual([])
  })
})

describe('KanbanView on desktop', () => {
  it('has no column tabs', async () => {
    render(
      withRouter(
        <KanbanView
          collection={makeCollection()}
          viewBlock={makeView()}
          onCollectionUpdated={vi.fn()}
        />,
      ),
    )
    await screen.findByRole('region', { name: 'Kanban board' })
    expect(screen.queryByRole('group', { name: 'Kanban columns' })).not.toBeInTheDocument()
  })
})

// platform/unify-item-menus — the card's entry menu against its drag.
describe('KanbanView card menu', () => {
  const renderBoard = async () => {
    vi.mocked(listFilteredCollectionEntries).mockResolvedValue([
      makeEntry('e1', 'Buy milk', { Status: 'To do' }),
    ])
    render(
      withRouter(
        <KanbanView collection={makeCollection()} viewBlock={makeView()} onCollectionUpdated={vi.fn()} />,
      ),
    )
    return screen.findByRole('button', { name: /Buy milk — drag/ })
  }
  const status = () => screen.getAllByRole('status').map((s) => s.textContent).join(' ')

  it('right-click opens it; Delete trashes the entry after a confirm', async () => {
    const card = await renderBoard()
    fireEvent.contextMenu(card)
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Delete' }))
    await waitFor(() => expect(deleteBlock).toHaveBeenCalledWith('e1'))
    await waitFor(() =>
      expect(screen.queryByRole('button', { name: /Buy milk — drag/ })).not.toBeInTheDocument(),
    )
  })

  it('Shift+F10 on the focused card opens it without picking the card up', async () => {
    const card = await renderBoard()
    card.focus()
    fireEvent.keyDown(card, { key: 'F10', code: 'F10', shiftKey: true })
    const menu = await screen.findByRole('menu')
    await waitFor(() => expect(menu.contains(document.activeElement)).toBe(true))
    expect(status()).not.toContain('Picked up')
  })

  it('a still hold opens the menu and puts the lifted card back', async () => {
    const card = await renderBoard()
    vi.useFakeTimers()
    try {
      fireEvent.touchStart(card, { touches: [{ clientX: 50, clientY: 50 }] })
      act(() => {
        vi.advanceTimersByTime(300)
      })
      // The card lifted (dnd-kit's 250ms touch delay)...
      expect(status()).toContain('Picked up Buy milk')
      act(() => {
        vi.advanceTimersByTime(300)
      })
    } finally {
      vi.useRealTimers()
    }
    // ...then the 500ms hold opened the menu and cancelled the drag.
    expect(await screen.findByRole('menu')).toBeInTheDocument()
    await waitFor(() => expect(status()).toContain('Move cancelled'))
    expect(updateEntryValues).not.toHaveBeenCalled()
  })

  it('a hold that moves stays a drag, with no menu', async () => {
    const card = await renderBoard()
    vi.useFakeTimers()
    try {
      fireEvent.touchStart(card, { touches: [{ clientX: 50, clientY: 50 }] })
      act(() => {
        vi.advanceTimersByTime(300)
      })
      fireEvent.touchMove(card, { touches: [{ clientX: 50, clientY: 90 }] })
      act(() => {
        vi.advanceTimersByTime(600)
      })
    } finally {
      vi.useRealTimers()
    }
    expect(status()).toContain('Picked up Buy milk')
    expect(status()).not.toContain('Move cancelled')
    expect(screen.queryByRole('menu')).not.toBeInTheDocument()
    fireEvent.touchEnd(card)
  })
})
