import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { DatabaseHeader } from './DatabaseHeader'
import { ViewTabs } from './ViewTabs'
import { emptyViewConfig, type Block, type Property } from '@/lib/types'

// The property editor talks to the API; its placement is all that
// matters here.
vi.mock('./PropertyEditor', () => ({
  PropertyEditor: () => <button type="button">Add property</button>,
}))

function block(id: string, type: string, properties: Record<string, unknown>): Block {
  return {
    id,
    type,
    parentId: 'page-1',
    sortOrder: 0,
    version: 1,
    properties,
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-09-01T00:00:00Z',
    updatedAt: '2026-09-01T00:00:00Z',
  } as Block
}

const schema: Property[] = [{ name: 'Title', type: 'text' }]
const collection = block('col-1', 'collection', { title: 'Reading list' })
const views = [
  block('v1', 'collection-view', { viewType: 'table', name: 'All' }),
  block('v2', 'collection-view', { viewType: 'table', name: 'Unread' }),
]

function renderHeader(embedded: boolean) {
  return render(
    <DatabaseHeader
      collection={collection}
      schema={schema}
      config={emptyViewConfig()}
      onConfigChange={vi.fn()}
      onCollectionUpdated={vi.fn()}
      embedded={embedded}
      viewTabs={<ViewTabs views={views} activeViewId="v1" schema={schema} onSelect={vi.fn()} />}
      titleAction={<button type="button">Open as full page</button>}
      showColumns
    />,
  )
}

describe('DatabaseHeader', () => {
  it.each([true, false])('only the view tabs scroll (embedded: %s)', (embedded) => {
    renderHeader(embedded)
    const controls = screen.getByTestId('database-header-controls')
    const scrollers = [controls, ...controls.querySelectorAll('*')].filter((el) =>
      el.className.toString().includes('overflow-x-auto'),
    )
    expect(scrollers).toEqual([screen.getByRole('tablist', { name: 'Database views' })])
    expect(scrollers[0]).toHaveClass('scrollbar-hide', 'overflow-y-hidden')
    // Every level from the cluster down to the tab strip may shrink.
    expect(controls).toHaveClass('min-w-0')
  })

  it.each([true, false])('wraps the controls below rather than overflowing (embedded: %s)', (embedded) => {
    renderHeader(embedded)
    const controls = screen.getByTestId('database-header-controls')
    expect(controls.parentElement).toHaveClass('flex-wrap')
    expect(controls).toHaveClass('flex-wrap', 'max-w-full')
    const toolbar = screen.getByRole('toolbar', { name: 'Database view controls' })
    expect(toolbar).toHaveClass('flex-wrap', 'max-w-full')
    expect(toolbar.parentElement).toHaveClass('flex-wrap')
    // The tab strip keeps a usable width so views stay switchable.
    const tabSlot = screen.getByRole('tablist', { name: 'Database views' }).closest('.min-w-24')
    expect(tabSlot).not.toBeNull()
  })

  it('keeps open-full-page and the property editor from shrinking', () => {
    renderHeader(true)
    expect(screen.getByRole('button', { name: 'Open as full page' }).parentElement).toHaveClass(
      'shrink-0',
    )
    expect(screen.getByRole('button', { name: 'Add property' }).parentElement).toHaveClass(
      'shrink-0',
    )
    expect(screen.getByRole('button', { name: 'Columns' })).toBeInTheDocument()
  })

  it('truncates a long embedded title instead of pushing the controls out', () => {
    renderHeader(true)
    const title = screen.getByRole('heading', { name: 'Reading list' })
    expect(title).toHaveClass('truncate', 'min-w-0')
    expect(title).toHaveAttribute('title', 'Reading list')
  })
})
