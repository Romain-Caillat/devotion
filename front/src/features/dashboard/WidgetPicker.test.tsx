import { afterEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { Toaster } from 'sonner'
import { WidgetPicker } from './WidgetPicker'
import type { Block } from '@/lib/types'

vi.mock('@/lib/api', () => ({
  addWidget: vi.fn(),
  listPageTree: vi.fn(),
  ApiError: class ApiError extends Error {
    code: string
    constructor(message: string, code = 'VALIDATION_ERROR') {
      super(message)
      this.code = code
      this.name = 'ApiError'
    }
  },
}))

import { addWidget, listPageTree } from '@/lib/api'

afterEach(() => vi.clearAllMocks())

const dashboard: Block = {
  id: 'dash-1',
  type: 'dashboard',
  parentId: null,
  sortOrder: 0,
  version: 1,
  properties: { title: 'Home', layout: [] },
  alive: true,
  createdBy: null,
  updatedBy: null,
  createdAt: '',
  updatedAt: '',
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

function mountPicker() {
  return render(
    <>
      <WidgetPicker
        dashboardId="dash-1"
        triggerLabel="Add widget"
        triggerAriaLabel="Add widget"
      />
      <Toaster />
    </>,
  )
}

describe('WidgetPicker (Story 3.2)', () => {
  it('Step 1 lists all four widget types when the trigger is clicked', async () => {
    mountPicker()
    fireEvent.click(screen.getByRole('button', { name: 'Add widget' }))
    await waitFor(() => {
      expect(screen.getByRole('menuitem', { name: /^List/i })).toBeInTheDocument()
    })
    expect(screen.getByRole('menuitem', { name: /^Metrics/i })).toBeInTheDocument()
    expect(screen.getByRole('menuitem', { name: /^Calendar/i })).toBeInTheDocument()
    expect(screen.getByRole('menuitem', { name: /^Text/i })).toBeInTheDocument()
  })

  it('Picking Text immediately calls addWidget without a Step 2', async () => {
    vi.mocked(addWidget).mockResolvedValue(dashboard)
    const onAdded = vi.fn()
    render(
      <>
        <WidgetPicker
          dashboardId="dash-1"
          triggerLabel="Add widget"
          triggerAriaLabel="Add widget"
          onWidgetAdded={onAdded}
        />
        <Toaster />
      </>,
    )
    fireEvent.click(screen.getByRole('button', { name: 'Add widget' }))
    await waitFor(() => {
      expect(screen.getByRole('menuitem', { name: /^Text/i })).toBeInTheDocument()
    })
    fireEvent.click(screen.getByRole('menuitem', { name: /^Text/i }))
    await waitFor(() => {
      expect(addWidget).toHaveBeenCalledWith('dash-1', {
        type: 'text',
        dataSourceId: null,
      })
    })
    await waitFor(() => {
      expect(onAdded).toHaveBeenCalledWith(dashboard)
    })
  })

  it('Picking List advances to Step 2 (collection picker)', async () => {
    vi.mocked(listPageTree).mockResolvedValue([collection])
    mountPicker()
    fireEvent.click(screen.getByRole('button', { name: 'Add widget' }))
    await waitFor(() => {
      expect(screen.getByRole('menuitem', { name: /^List/i })).toBeInTheDocument()
    })
    fireEvent.click(screen.getByRole('menuitem', { name: /^List/i }))
    await waitFor(() => {
      expect(screen.getByRole('option', { name: 'Tasks' })).toBeInTheDocument()
    })
  })

  it('Selecting a collection on Step 2 calls addWidget with the source id', async () => {
    vi.mocked(listPageTree).mockResolvedValue([collection])
    vi.mocked(addWidget).mockResolvedValue(dashboard)
    mountPicker()
    fireEvent.click(screen.getByRole('button', { name: 'Add widget' }))
    fireEvent.click(await screen.findByRole('menuitem', { name: /^List/i }))
    fireEvent.click(await screen.findByRole('option', { name: 'Tasks' }))
    await waitFor(() => {
      expect(addWidget).toHaveBeenCalledWith('dash-1', {
        type: 'list',
        dataSourceId: 'coll-1',
      })
    })
  })

  it('Escape on Step 2 returns to Step 1 (does not close the popover)', async () => {
    // Review patch (P20) — AC8 requires `Esc` to step back from Step 2,
    // not close the popover entirely. Wired via a `keydown` handler on
    // PopoverContent that calls preventDefault + step reset on Step 2.
    vi.mocked(listPageTree).mockResolvedValue([collection])
    mountPicker()
    fireEvent.click(screen.getByRole('button', { name: 'Add widget' }))
    fireEvent.click(await screen.findByRole('menuitem', { name: /^List/i }))
    // On Step 2 — the collection picker is rendered.
    await screen.findByRole('option', { name: 'Tasks' })
    // Press Escape inside the popover content.
    const popoverContent = screen.getByRole('dialog', { name: 'Widget picker' })
    fireEvent.keyDown(popoverContent, { key: 'Escape', code: 'Escape' })
    // Step 1 type list re-appears; popover stays open.
    await waitFor(() => {
      expect(
        screen.getByRole('menuitem', { name: /^List/i }),
      ).toBeInTheDocument()
    })
    // Sanity: the collection picker is gone.
    expect(screen.queryByRole('option', { name: 'Tasks' })).toBeNull()
  })

  it('"Back" button on Step 2 returns to Step 1 without closing', async () => {
    vi.mocked(listPageTree).mockResolvedValue([collection])
    mountPicker()
    fireEvent.click(screen.getByRole('button', { name: 'Add widget' }))
    fireEvent.click(await screen.findByRole('menuitem', { name: /^Metrics/i }))
    await screen.findByRole('option', { name: 'Tasks' })
    fireEvent.click(screen.getByRole('button', { name: /back to widget type/i }))
    // After Back: Step 1 type list visible again.
    await waitFor(() => {
      expect(screen.getByRole('menuitem', { name: /^Metrics/i })).toBeInTheDocument()
    })
  })

  it('Surfaces a specific toast for VALIDATION_ERROR_WIDGET_DATA_SOURCE_INVALID', async () => {
    const ApiErrorMod = (await import('@/lib/api')).ApiError
    vi.mocked(listPageTree).mockResolvedValue([collection])
    vi.mocked(addWidget).mockRejectedValue(
      new ApiErrorMod(
        'Widget data source coll-1 not found',
        'VALIDATION_ERROR_WIDGET_DATA_SOURCE_INVALID',
      ),
    )
    mountPicker()
    fireEvent.click(screen.getByRole('button', { name: 'Add widget' }))
    fireEvent.click(await screen.findByRole('menuitem', { name: /^Calendar/i }))
    fireEvent.click(await screen.findByRole('option', { name: 'Tasks' }))
    await waitFor(() => {
      expect(screen.getByText(/database not found/i)).toBeInTheDocument()
    })
  })

  it('asks which panel a live widget shows, never a database', async () => {
    vi.mocked(addWidget).mockResolvedValue({ id: 'dash-1' } as Block)
    render(<WidgetPicker dashboardId="dash-1" triggerLabel="+ Widget" />)
    fireEvent.click(screen.getByRole('button'))
    fireEvent.click(await screen.findByRole('menuitem', { name: /^Live/ }))
    fireEvent.click(await screen.findByRole('menuitem', { name: /^Minecraft/ }))
    await waitFor(() =>
      expect(addWidget).toHaveBeenCalledWith('dash-1', {
        type: 'live',
        dataSourceId: null,
        config: { panel: 'minecraft' },
      }),
    )
  })
})
