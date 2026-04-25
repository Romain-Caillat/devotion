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
  // Story 2.5 — View Type radiogroup
  // ==========================================================

  it('renders a View Type radiogroup with Table, Kanban, and Calendar', () => {
    render(
      <DatabaseToolbar
        schema={schema()}
        config={emptyViewConfig()}
        onConfigChange={vi.fn()}
      />,
    )
    const radiogroup = screen.getByRole('radiogroup', { name: 'View type' })
    expect(radiogroup).toBeInTheDocument()
    expect(screen.getByRole('radio', { name: 'Table' })).toBeInTheDocument()
    expect(screen.getByRole('radio', { name: 'Kanban' })).toBeInTheDocument()
    expect(screen.getByRole('radio', { name: 'Calendar' })).toBeInTheDocument()
  })

  it('marks the current viewType as checked', () => {
    render(
      <DatabaseToolbar
        schema={schema()}
        config={{ ...emptyViewConfig(), viewType: 'kanban' }}
        onConfigChange={vi.fn()}
      />,
    )
    expect(screen.getByRole('radio', { name: 'Kanban' })).toHaveAttribute(
      'aria-checked',
      'true',
    )
    expect(screen.getByRole('radio', { name: 'Table' })).toHaveAttribute(
      'aria-checked',
      'false',
    )
  })

  it('emits onConfigChange with the new viewType on radio click', () => {
    const onConfigChange = vi.fn()
    render(
      <DatabaseToolbar
        schema={schema()}
        config={emptyViewConfig()}
        onConfigChange={onConfigChange}
      />,
    )
    fireEvent.click(screen.getByRole('radio', { name: 'Kanban' }))
    expect(onConfigChange).toHaveBeenCalledWith(
      expect.objectContaining({ viewType: 'kanban' }),
    )
  })

  it('no-ops when clicking the already-active viewType', () => {
    const onConfigChange = vi.fn()
    render(
      <DatabaseToolbar
        schema={schema()}
        config={emptyViewConfig()}
        onConfigChange={onConfigChange}
      />,
    )
    fireEvent.click(screen.getByRole('radio', { name: 'Table' }))
    expect(onConfigChange).not.toHaveBeenCalled()
  })

  it('disables the Group popover when the view is Kanban', () => {
    render(
      <DatabaseToolbar
        schema={schema()}
        config={{ ...emptyViewConfig(), viewType: 'kanban' }}
        onConfigChange={vi.fn()}
      />,
    )
    // The trigger button is replaced by an inert <span> with
    // aria-disabled="true".
    expect(screen.queryByRole('button', { name: 'Group by' })).toBeNull()
    const group = screen.getByText(/Group/i, { selector: 'span' })
    expect(group).toBeInTheDocument()
  })

  // ==========================================================
  // Story 2.6 — Calendar variant
  // ==========================================================

  it('emits onConfigChange with viewType=calendar on Calendar click', () => {
    const onConfigChange = vi.fn()
    render(
      <DatabaseToolbar
        schema={schema()}
        config={emptyViewConfig()}
        onConfigChange={onConfigChange}
      />,
    )
    fireEvent.click(screen.getByRole('radio', { name: 'Calendar' }))
    expect(onConfigChange).toHaveBeenCalledWith(
      expect.objectContaining({ viewType: 'calendar' }),
    )
  })

  it('marks Calendar as checked when active', () => {
    render(
      <DatabaseToolbar
        schema={schema()}
        config={{ ...emptyViewConfig(), viewType: 'calendar' }}
        onConfigChange={vi.fn()}
      />,
    )
    expect(screen.getByRole('radio', { name: 'Calendar' })).toHaveAttribute(
      'aria-checked',
      'true',
    )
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
    const group = screen.getByText(/Group/i, { selector: 'span' })
    expect(group).toBeInTheDocument()
  })

  it('shows a hint on Calendar button when no Date property exists', () => {
    render(
      <DatabaseToolbar
        schema={schema()}
        config={emptyViewConfig()}
        onConfigChange={vi.fn()}
      />,
    )
    const calendarButton = screen.getByRole('radio', { name: 'Calendar' })
    expect(calendarButton).toHaveAttribute(
      'title',
      'Add a Date column to enable Calendar.',
    )
  })

  it('omits the Calendar hint when a Date property exists', () => {
    const schemaWithDate: Property[] = [
      ...schema(),
      { name: 'Due', type: 'date' },
    ]
    render(
      <DatabaseToolbar
        schema={schemaWithDate}
        config={emptyViewConfig()}
        onConfigChange={vi.fn()}
      />,
    )
    const calendarButton = screen.getByRole('radio', { name: 'Calendar' })
    expect(calendarButton).not.toHaveAttribute('title')
  })

  it('disabled fallback renders a third inert Calendar span', () => {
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
    expect(screen.getByText('Calendar', { selector: 'span' })).toBeInTheDocument()
  })
})
