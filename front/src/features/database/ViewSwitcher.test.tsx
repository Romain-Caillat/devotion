import { render, screen, fireEvent } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import axe from 'axe-core'
import { ViewSwitcher } from './ViewSwitcher'
import type { Property } from '@/lib/types'

function schemaTextOnly(): Property[] {
  return [{ name: 'Title', type: 'text' }]
}

function schemaWithSelect(): Property[] {
  return [
    { name: 'Title', type: 'text' },
    { name: 'Status', type: 'select' },
  ]
}

function schemaWithDate(): Property[] {
  return [
    { name: 'Title', type: 'text' },
    { name: 'Due', type: 'date' },
  ]
}

function schemaFull(): Property[] {
  return [
    { name: 'Title', type: 'text' },
    { name: 'Status', type: 'select' },
    { name: 'Due', type: 'date' },
  ]
}

describe('ViewSwitcher (Story 2.9)', () => {
  it('renders 5 tabs in a tablist with the correct active selection', () => {
    render(
      <ViewSwitcher
        schema={schemaFull()}
        activeViewType="kanban"
        onChange={vi.fn()}
      />,
    )
    const tablist = screen.getByRole('tablist', { name: 'Database views' })
    expect(tablist).toBeInTheDocument()

    const tabs = screen.getAllByRole('tab')
    expect(tabs).toHaveLength(5)
    const labels = tabs.map((t) => t.textContent)
    expect(labels).toEqual(['Table', 'Kanban', 'Calendar', 'Gallery', 'Timeline'])

    // The active tab is selected; the others are not.
    expect(screen.getByRole('tab', { name: 'Kanban' })).toHaveAttribute(
      'aria-selected',
      'true',
    )
    expect(screen.getByRole('tab', { name: 'Table' })).toHaveAttribute(
      'aria-selected',
      'false',
    )
  })

  it('clicking a tab fires onChange with the right viewType', () => {
    const onChange = vi.fn()
    render(
      <ViewSwitcher
        schema={schemaFull()}
        activeViewType="table"
        onChange={onChange}
      />,
    )
    fireEvent.click(screen.getByRole('tab', { name: 'Calendar' }))
    expect(onChange).toHaveBeenCalledWith('calendar')

    fireEvent.click(screen.getByRole('tab', { name: 'Timeline' }))
    expect(onChange).toHaveBeenLastCalledWith('timeline')
  })

  it('shows precondition hints when the relevant schema property is missing', () => {
    render(
      <ViewSwitcher
        schema={schemaTextOnly()}
        activeViewType="table"
        onChange={vi.fn()}
      />,
    )
    expect(screen.getByRole('tab', { name: 'Kanban' })).toHaveAttribute(
      'title',
      'Add a Select column to enable Kanban.',
    )
    expect(screen.getByRole('tab', { name: 'Calendar' })).toHaveAttribute(
      'title',
      'Add a Date column to enable Calendar.',
    )
    expect(screen.getByRole('tab', { name: 'Timeline' })).toHaveAttribute(
      'title',
      'Add a Date column to enable Timeline.',
    )
    // Table and Gallery never have hints.
    expect(screen.getByRole('tab', { name: 'Table' })).not.toHaveAttribute('title')
    expect(screen.getByRole('tab', { name: 'Gallery' })).not.toHaveAttribute('title')
  })

  it('omits the Kanban hint when a Select property exists', () => {
    render(
      <ViewSwitcher
        schema={schemaWithSelect()}
        activeViewType="table"
        onChange={vi.fn()}
      />,
    )
    expect(screen.getByRole('tab', { name: 'Kanban' })).not.toHaveAttribute('title')
    // Calendar and Timeline still complain (no Date property).
    expect(screen.getByRole('tab', { name: 'Calendar' })).toHaveAttribute(
      'title',
      'Add a Date column to enable Calendar.',
    )
  })

  it('omits the Date hints when a Date property exists', () => {
    render(
      <ViewSwitcher
        schema={schemaWithDate()}
        activeViewType="table"
        onChange={vi.fn()}
      />,
    )
    expect(screen.getByRole('tab', { name: 'Calendar' })).not.toHaveAttribute('title')
    expect(screen.getByRole('tab', { name: 'Timeline' })).not.toHaveAttribute('title')
  })

  it('disabled mode keeps the tablist semantics and suppresses onChange', () => {
    const onChange = vi.fn()
    render(
      <ViewSwitcher
        schema={schemaFull()}
        activeViewType="table"
        onChange={onChange}
        disabled
      />,
    )
    // Same role tree under disabled — the SR user hears the same structure.
    expect(screen.getByRole('tablist', { name: 'Database views' })).toBeInTheDocument()
    expect(screen.getAllByRole('tab')).toHaveLength(5)
    // Clicks must not propagate to onChange.
    fireEvent.click(screen.getByRole('tab', { name: 'Kanban' }))
    expect(onChange).not.toHaveBeenCalled()
  })

  it('ArrowRight / ArrowLeft move the roving tabindex through the tablist', () => {
    // The base-ui Tabs primitive uses a roving-tabindex pattern: only
    // the active tab carries `tabindex=0`; the rest carry `tabindex=-1`.
    // ArrowKey nav advances the `tabindex=0` slot (the user-visible
    // contract is what the next Tab keypress lands on, regardless of
    // whether JSDOM moves DOM focus synchronously).
    render(
      <ViewSwitcher
        schema={schemaFull()}
        activeViewType="table"
        onChange={vi.fn()}
      />,
    )
    const tableTab = screen.getByRole('tab', { name: 'Table' })
    const kanbanTab = screen.getByRole('tab', { name: 'Kanban' })
    expect(tableTab).toHaveAttribute('tabindex', '0')
    expect(kanbanTab).toHaveAttribute('tabindex', '-1')

    tableTab.focus()
    fireEvent.keyDown(tableTab, { key: 'ArrowRight' })
    expect(kanbanTab).toHaveAttribute('tabindex', '0')
    expect(tableTab).toHaveAttribute('tabindex', '-1')
  })

  it('passes axe-core with zero violations', async () => {
    const { container } = render(
      <ViewSwitcher
        schema={schemaFull()}
        activeViewType="kanban"
        onChange={vi.fn()}
      />,
    )
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})
