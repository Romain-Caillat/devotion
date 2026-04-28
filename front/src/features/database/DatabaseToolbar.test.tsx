import { render, screen, fireEvent } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import axe from 'axe-core'
import { DatabaseToolbar } from './DatabaseToolbar'
import { emptyViewConfig, type Property } from '@/lib/types'

function schema(): Property[] {
  return [
    { name: 'Title', type: 'text' },
    { name: 'Amount', type: 'number' },
    { name: 'Status', type: 'select' },
  ]
}

describe('DatabaseToolbar', () => {
  it('renders Filter, Sort, and Group triggers', () => {
    render(
      <DatabaseToolbar
        schema={schema()}
        config={emptyViewConfig()}
        onConfigChange={vi.fn()}
      />,
    )
    expect(screen.getByRole('button', { name: 'Filter' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Sort' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Group by' })).toBeInTheDocument()
  })

  it('shows count badges on Filter and Sort when non-empty', () => {
    render(
      <DatabaseToolbar
        schema={schema()}
        config={{
          viewType: 'table',
          filters: [{ property: 'Amount', operator: 'gt', value: 100 }],
          sorts: [
            { property: 'Amount', direction: 'asc' },
            { property: 'Status', direction: 'desc' },
          ],
          groupBy: 'Status',
        }}
        onConfigChange={vi.fn()}
      />,
    )
    expect(screen.getByRole('button', { name: 'Filter' })).toHaveTextContent('Filter · 1')
    expect(screen.getByRole('button', { name: 'Sort' })).toHaveTextContent('Sort · 2')
    expect(screen.getByRole('button', { name: 'Group by' })).toHaveTextContent('Group: Status')
  })

  it('opening one popover closes any previously-open popover', () => {
    render(
      <DatabaseToolbar
        schema={schema()}
        config={emptyViewConfig()}
        onConfigChange={vi.fn()}
      />,
    )
    // Open Filter.
    fireEvent.click(screen.getByRole('button', { name: 'Filter' }))
    expect(
      screen.queryByRole('button', { name: '+ Add filter' }),
    ).toBeInTheDocument()

    // Open Sort → Filter content must close.
    fireEvent.click(screen.getByRole('button', { name: 'Sort' }))
    // Filter add button no longer in the DOM (popover closed).
    expect(screen.queryByRole('button', { name: '+ Add filter' })).toBeNull()
    expect(screen.queryByRole('button', { name: '+ Add sort' })).toBeInTheDocument()
  })

  it('passes axe-core with no popover open', async () => {
    const { container } = render(
      <DatabaseToolbar
        schema={schema()}
        config={emptyViewConfig()}
        onConfigChange={vi.fn()}
      />,
    )
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })

  // ==========================================================
  // Story 2.9 — ViewSwitcher tablist (replaces the 2.5 radiogroup)
  //
  // Tab-level coverage (5 tabs, hints, click handler, axe-core, ArrowKey
  // nav) lives in ViewSwitcher.test.tsx. The tests below cover the
  // DatabaseToolbar-specific integration surface only:
  // - the toolbar renders the tablist (not a radiogroup)
  // - flipping a tab calls onConfigChange with the new viewType
  // - the GroupPopover is disabled / enabled per viewType
  // - the disabled-toolbar fallback keeps the tablist semantics
  // ==========================================================

  it('renders a tablist of 5 view tabs (Story 2.9)', () => {
    render(
      <DatabaseToolbar
        schema={schema()}
        config={emptyViewConfig()}
        onConfigChange={vi.fn()}
      />,
    )
    expect(screen.getByRole('tablist', { name: 'Database views' })).toBeInTheDocument()
    expect(screen.getAllByRole('tab')).toHaveLength(5)
  })

  it('flipping a tab calls onConfigChange with the new viewType', () => {
    const onConfigChange = vi.fn()
    render(
      <DatabaseToolbar
        schema={schema()}
        config={emptyViewConfig()}
        onConfigChange={onConfigChange}
      />,
    )
    fireEvent.click(screen.getByRole('tab', { name: 'Kanban' }))
    expect(onConfigChange).toHaveBeenCalledWith(
      expect.objectContaining({ viewType: 'kanban' }),
    )
  })

  it('disables the Group popover when the view is Kanban', () => {
    render(
      <DatabaseToolbar
        schema={schema()}
        config={{ ...emptyViewConfig(), viewType: 'kanban' }}
        onConfigChange={vi.fn()}
      />,
    )
    expect(screen.queryByRole('button', { name: 'Group by' })).toBeNull()
    const group = screen.getByText(/Group/i, { selector: 'span' })
    expect(group).toBeInTheDocument()
  })

  it('disables the Group popover when the view is Calendar', () => {
    render(
      <DatabaseToolbar
        schema={schema()}
        config={{ ...emptyViewConfig(), viewType: 'calendar' }}
        onConfigChange={vi.fn()}
      />,
    )
    expect(screen.queryByRole('button', { name: 'Group by' })).toBeNull()
  })

  it('disables the Group popover when the view is Timeline', () => {
    render(
      <DatabaseToolbar
        schema={schema()}
        config={{ ...emptyViewConfig(), viewType: 'timeline' }}
        onConfigChange={vi.fn()}
      />,
    )
    expect(screen.queryByRole('button', { name: 'Group by' })).toBeNull()
  })

  it('Group popover stays enabled in Gallery (Select-typed groupBy is optional)', () => {
    render(
      <DatabaseToolbar
        schema={schema()}
        config={{ ...emptyViewConfig(), viewType: 'gallery' }}
        onConfigChange={vi.fn()}
      />,
    )
    expect(screen.getByRole('button', { name: 'Group by' })).toBeInTheDocument()
  })

  it('disabled fallback keeps the tablist semantics (no inert spans)', () => {
    render(
      <DatabaseToolbar
        schema={schema()}
        config={emptyViewConfig()}
        onConfigChange={vi.fn()}
        disabled
        disabledReason="Loading…"
      />,
    )
    const toolbar = screen.getByRole('toolbar', {
      name: 'Database view controls (disabled)',
    })
    expect(toolbar).toBeInTheDocument()
    // Same tablist surface as the enabled variant — sr users hear the
    // same structure under both states.
    expect(screen.getByRole('tablist', { name: 'Database views' })).toBeInTheDocument()
    expect(screen.getAllByRole('tab')).toHaveLength(5)
  })
})
