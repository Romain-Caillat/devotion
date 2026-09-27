import { render, screen, fireEvent } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import { useState } from 'react'
import axe from 'axe-core'
import { DatabaseToolbar } from './DatabaseToolbar'
import { emptyViewConfig, type Property, type ViewConfig } from '@/lib/types'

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
          hiddenProperties: [],
          hiddenOptions: [],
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

  it('Columns picker hides a column, never offers the title, and shows it again', () => {
    const onConfigChange = vi.fn()
    const { rerender } = render(
      <DatabaseToolbar
        schema={schema()}
        config={emptyViewConfig()}
        onConfigChange={onConfigChange}
        showColumns
      />,
    )
    fireEvent.click(screen.getByRole('button', { name: 'Columns' }))
    expect(screen.queryByRole('checkbox', { name: 'Title' })).toBeNull()
    fireEvent.click(screen.getByRole('checkbox', { name: 'Amount' }))
    expect(onConfigChange).toHaveBeenLastCalledWith(
      expect.objectContaining({ hiddenProperties: ['Amount'] }),
    )

    rerender(
      <DatabaseToolbar
        schema={schema()}
        config={{ ...emptyViewConfig(), hiddenProperties: ['amount'] }}
        onConfigChange={onConfigChange}
        showColumns
      />,
    )
    const amount = screen.getByRole('checkbox', { name: 'Amount' })
    expect(amount).not.toBeChecked()
    fireEvent.click(amount)
    expect(onConfigChange).toHaveBeenLastCalledWith(
      expect.objectContaining({ hiddenProperties: [] }),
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

  describe('a filter without a value (polish-errors-lang)', () => {
    function Harness({ onConfigChange }: { onConfigChange: (c: ViewConfig) => void }) {
      const [config, setConfig] = useState<ViewConfig>(emptyViewConfig())
      return (
        <DatabaseToolbar
          schema={schema()}
          config={config}
          onConfigChange={(next) => {
            onConfigChange(next)
            setConfig(next)
          }}
        />
      )
    }

    it('stays on screen, unsent, until it gets a value', () => {
      const onConfigChange = vi.fn()
      render(<Harness onConfigChange={onConfigChange} />)
      fireEvent.click(screen.getByRole('button', { name: 'Filter' }))
      fireEvent.click(screen.getByRole('button', { name: '+ Add filter' }))
      expect(screen.getByLabelText('Filter property')).toBeInTheDocument()
      expect(onConfigChange).not.toHaveBeenCalled()

      // A value-free operator makes the row complete: it is sent.
      fireEvent.change(screen.getByLabelText('Filter operator'), { target: { value: 'is_empty' } })
      expect(onConfigChange).toHaveBeenLastCalledWith(
        expect.objectContaining({ filters: [{ property: 'Title', operator: 'is_empty', value: undefined }] }),
      )
    })

    it('is dropped when the popover closes without a value', () => {
      const onConfigChange = vi.fn()
      render(<Harness onConfigChange={onConfigChange} />)
      fireEvent.click(screen.getByRole('button', { name: 'Filter' }))
      fireEvent.click(screen.getByRole('button', { name: '+ Add filter' }))
      fireEvent.click(screen.getByRole('button', { name: 'Filter' }))
      fireEvent.click(screen.getByRole('button', { name: 'Filter' }))
      expect(screen.getByText('No filters yet.')).toBeInTheDocument()
      expect(screen.queryByLabelText('Filter property')).toBeNull()
      expect(onConfigChange).not.toHaveBeenCalled()
    })
  })
})
