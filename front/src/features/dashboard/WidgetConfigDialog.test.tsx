import { afterEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { Toaster } from 'sonner'
import { WidgetConfigDialog } from './WidgetConfigDialog'
import type { Block, WidgetLayoutEntry } from '@/lib/types'

vi.mock('@/lib/api', () => ({
  patchWidget: vi.fn(),
  listPageTree: vi.fn(),
  getBlockGql: vi.fn(),
  ApiError: class ApiError extends Error {
    code: string
    constructor(message: string, code = 'VALIDATION_ERROR') {
      super(message)
      this.code = code
      this.name = 'ApiError'
    }
  },
}))

import { getBlockGql, listPageTree, patchWidget } from '@/lib/api'

afterEach(() => vi.clearAllMocks())

function makeCollection(id: string, title: string, schema: unknown[] = []): Block {
  return {
    id,
    type: 'collection',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title, schema },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '',
    updatedAt: '',
  }
}

const collA = makeCollection('coll-a', 'Tasks')
const collB = makeCollection('coll-b', 'Recipes')

const dashboard: Block = {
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
  createdAt: '',
  updatedAt: '',
}

const listEntry: WidgetLayoutEntry = {
  id: 'w-1',
  type: 'list',
  dataSourceId: 'coll-a',
  x: 0,
  y: 0,
  w: 2,
  h: 3,
  config: {},
}

function mountDialog(overrides?: {
  entry?: WidgetLayoutEntry
  onPatched?: (b: Block) => void
  collections?: Block[]
  source?: Block | null
}) {
  vi.mocked(listPageTree).mockResolvedValue(overrides?.collections ?? [collA, collB])
  if (overrides?.source !== undefined) {
    if (overrides.source === null) {
      vi.mocked(getBlockGql).mockRejectedValue(new Error('not found'))
    } else {
      vi.mocked(getBlockGql).mockResolvedValue(overrides.source)
    }
  } else {
    vi.mocked(getBlockGql).mockResolvedValue(collA)
  }
  return render(
    <>
      <WidgetConfigDialog
        dashboardId="dash-1"
        entry={overrides?.entry ?? listEntry}
        open
        onOpenChange={() => {}}
        onPatched={overrides?.onPatched}
      />
      <Toaster />
    </>,
  )
}

describe('WidgetConfigDialog (Story 3.2 + 3.3)', () => {
  // ---- Story 3.2 carryovers (still must pass) ----

  it('pre-selects the entry`s current dataSourceId', async () => {
    mountDialog()
    await waitFor(() => {
      expect(screen.getByRole('option', { name: 'Tasks' })).toBeInTheDocument()
    })
    expect(screen.getByRole('option', { name: 'Tasks' })).toHaveAttribute(
      'aria-selected',
      'true',
    )
    expect(screen.getByRole('option', { name: 'Recipes' })).toHaveAttribute(
      'aria-selected',
      'false',
    )
  })

  it('Save calls patchWidget with the picked id (List widget)', async () => {
    vi.mocked(patchWidget).mockResolvedValue(dashboard)
    const onPatched = vi.fn()
    mountDialog({ onPatched })
    await screen.findByRole('option', { name: 'Recipes' })
    fireEvent.click(screen.getByRole('option', { name: 'Recipes' }))
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))
    await waitFor(() => {
      expect(patchWidget).toHaveBeenCalledWith('dash-1', 'w-1', {
        dataSourceId: 'coll-b',
      })
    })
    await waitFor(() => {
      expect(onPatched).toHaveBeenCalledWith(dashboard)
    })
  })

  it('Cancel closes without calling patchWidget', async () => {
    const onOpenChange = vi.fn()
    vi.mocked(listPageTree).mockResolvedValue([collA, collB])
    vi.mocked(getBlockGql).mockResolvedValue(collA)
    render(
      <WidgetConfigDialog
        dashboardId="dash-1"
        entry={listEntry}
        open
        onOpenChange={onOpenChange}
      />,
    )
    await screen.findByRole('option', { name: 'Tasks' })
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(patchWidget).not.toHaveBeenCalled()
    expect(onOpenChange).toHaveBeenCalledWith(false)
  })

  // ---- Story 3.3 — per-type panels ----

  it('text widget shows a textarea + char counter and hides the source picker', async () => {
    const textEntry: WidgetLayoutEntry = {
      id: 'w-text',
      type: 'text',
      dataSourceId: null,
      x: 0,
      y: 0,
      w: 2,
      h: 2,
      config: { markdown: 'hello' },
    }
    render(
      <WidgetConfigDialog
        dashboardId="dash-1"
        entry={textEntry}
        open
        onOpenChange={() => {}}
      />,
    )
    expect(screen.getByLabelText(/markdown/i)).toBeInTheDocument()
    expect(screen.getByTestId('text-char-counter')).toHaveTextContent(`5 / 10000`)
    // Source picker is absent for Text widgets.
    expect(screen.queryByRole('listbox', { name: /databases/i })).toBeNull()
  })

  it('text save calls patchWidget with config.markdown only (no dataSourceId)', async () => {
    const onPatched = vi.fn()
    vi.mocked(patchWidget).mockResolvedValue(dashboard)
    const textEntry: WidgetLayoutEntry = {
      id: 'w-text',
      type: 'text',
      dataSourceId: null,
      x: 0,
      y: 0,
      w: 2,
      h: 2,
      config: { markdown: 'old' },
    }
    render(
      <>
        <WidgetConfigDialog
          dashboardId="dash-1"
          entry={textEntry}
          open
          onOpenChange={() => {}}
          onPatched={onPatched}
        />
        <Toaster />
      </>,
    )
    const ta = screen.getByLabelText(/markdown/i) as HTMLTextAreaElement
    fireEvent.change(ta, { target: { value: '# new' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))
    await waitFor(() => expect(patchWidget).toHaveBeenCalled())
    const lastCall = vi.mocked(patchWidget).mock.calls.at(-1)
    expect(lastCall?.[0]).toBe('dash-1')
    expect(lastCall?.[1]).toBe('w-text')
    expect(lastCall?.[2]).toEqual({ config: { markdown: '# new' } })
  })

  it('metrics widget shows aggregate + property selects; property disabled when count', async () => {
    const sourceWithNumberCol = makeCollection('coll-a', 'Tasks', [
      {
        id: 'col-amt',
        name: 'Amount',
        type: 'number',
        semanticTags: [],
        decorators: [],
        behavioralTags: [],
      },
    ])
    const metricsEntry: WidgetLayoutEntry = {
      id: 'w-met',
      type: 'metrics',
      dataSourceId: 'coll-a',
      x: 0,
      y: 0,
      w: 1,
      h: 2,
      config: { aggregate: 'count', property: null },
    }
    mountDialog({ entry: metricsEntry, source: sourceWithNumberCol })
    const aggSelect = (await screen.findByLabelText(/aggregate/i)) as HTMLSelectElement
    const propSelect = screen.getByLabelText(/^property$/i) as HTMLSelectElement
    expect(aggSelect.value).toBe('count')
    expect(propSelect).toBeDisabled()
    fireEvent.change(aggSelect, { target: { value: 'sum' } })
    expect(propSelect).not.toBeDisabled()
    // Wait for the source resolution + Number column to populate.
    await waitFor(() => {
      expect(screen.getByRole('option', { name: 'Amount' })).toBeInTheDocument()
    })
  })

  it('metrics save calls patchWidget with config.aggregate + config.property', async () => {
    const sourceWithNumberCol = makeCollection('coll-a', 'Tasks', [
      {
        id: 'col-amt',
        name: 'Amount',
        type: 'number',
        semanticTags: [],
        decorators: [],
        behavioralTags: [],
      },
    ])
    const metricsEntry: WidgetLayoutEntry = {
      id: 'w-met',
      type: 'metrics',
      dataSourceId: 'coll-a',
      x: 0,
      y: 0,
      w: 1,
      h: 2,
      config: { aggregate: 'count', property: null },
    }
    vi.mocked(patchWidget).mockResolvedValue(dashboard)
    const onPatched = vi.fn()
    mountDialog({ entry: metricsEntry, source: sourceWithNumberCol, onPatched })
    const aggSelect = (await screen.findByLabelText(/aggregate/i)) as HTMLSelectElement
    fireEvent.change(aggSelect, { target: { value: 'sum' } })
    await waitFor(() =>
      expect(screen.getByRole('option', { name: 'Amount' })).toBeInTheDocument(),
    )
    const propSelect = screen.getByLabelText(/^property$/i) as HTMLSelectElement
    fireEvent.change(propSelect, { target: { value: 'Amount' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))
    await waitFor(() => {
      const lastCall = vi.mocked(patchWidget).mock.calls.at(-1)
      expect(lastCall?.[2]).toEqual({
        config: { aggregate: 'sum', property: 'Amount' },
      })
    })
  })

  it('calendar widget shows a date column select and saves dateProperty', async () => {
    const sourceWithDateCol = makeCollection('coll-a', 'Tasks', [
      {
        id: 'col-due',
        name: 'Due',
        type: 'date',
        semanticTags: [],
        decorators: [],
        behavioralTags: [],
      },
    ])
    const calEntry: WidgetLayoutEntry = {
      id: 'w-cal',
      type: 'calendar',
      dataSourceId: 'coll-a',
      x: 0,
      y: 0,
      w: 4,
      h: 4,
      config: { dateProperty: null },
    }
    vi.mocked(patchWidget).mockResolvedValue(dashboard)
    mountDialog({ entry: calEntry, source: sourceWithDateCol })
    const sel = (await screen.findByLabelText(/date column/i)) as HTMLSelectElement
    await waitFor(() => {
      expect(screen.getByRole('option', { name: 'Due' })).toBeInTheDocument()
    })
    fireEvent.change(sel, { target: { value: 'Due' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))
    await waitFor(() => {
      const lastCall = vi.mocked(patchWidget).mock.calls.at(-1)
      expect(lastCall?.[2]).toEqual({ config: { dateProperty: 'Due' } })
    })
  })

  it('list widget shows only the source picker (no per-widget config fields)', async () => {
    mountDialog()
    await screen.findByRole('option', { name: 'Tasks' })
    expect(screen.queryByLabelText(/aggregate/i)).toBeNull()
    expect(screen.queryByLabelText(/markdown/i)).toBeNull()
    expect(screen.queryByLabelText(/date column/i)).toBeNull()
  })

  it('save omits config when the user only retargeted the source on a Metrics widget', async () => {
    const sourceWithNumberCol = makeCollection('coll-a', 'Tasks', [
      {
        id: 'col-amt',
        name: 'Amount',
        type: 'number',
        semanticTags: [],
        decorators: [],
        behavioralTags: [],
      },
    ])
    const metricsEntry: WidgetLayoutEntry = {
      id: 'w-met',
      type: 'metrics',
      dataSourceId: 'coll-a',
      x: 0,
      y: 0,
      w: 1,
      h: 2,
      config: { aggregate: 'count', property: null },
    }
    vi.mocked(patchWidget).mockResolvedValue(dashboard)
    mountDialog({ entry: metricsEntry, source: sourceWithNumberCol })
    await screen.findByRole('option', { name: 'Recipes' })
    // Just retarget the source — no aggregate / property change.
    fireEvent.click(screen.getByRole('option', { name: 'Recipes' }))
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))
    await waitFor(() => {
      const lastCall = vi.mocked(patchWidget).mock.calls.at(-1)
      expect(lastCall?.[2]).toEqual({ dataSourceId: 'coll-b' })
    })
  })
})
