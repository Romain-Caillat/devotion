import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import axe from 'axe-core'
import { ViewTabs, type ViewTabsActions } from './ViewTabs'
import type { Block, Property, ViewType } from '@/lib/types'

function view(id: string, viewType: ViewType, name: string): Block {
  return {
    id,
    type: 'collection-view',
    parentId: 'col-1',
    sortOrder: 0,
    version: 1,
    properties: { viewType, name },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-09-01T00:00:00Z',
    updatedAt: '2026-09-01T00:00:00Z',
  }
}

const schema: Property[] = [
  { name: 'Title', type: 'text' },
  { name: 'Status', type: 'select' },
]

function actions(): ViewTabsActions {
  return {
    onCreate: vi.fn(),
    onRename: vi.fn(),
    onDuplicate: vi.fn(),
    onMove: vi.fn(),
    onDelete: vi.fn(),
  }
}

const views = [view('v1', 'table', 'This week'), view('v2', 'table', 'Archived')]

describe('ViewTabs', () => {
  it('typing a new name is not hijacked by the tab keyboard navigation', () => {
    const a = actions()
    const onSelect = vi.fn()
    render(<ViewTabs views={views} activeViewId="v1" schema={schema} onSelect={onSelect} actions={a} />)

    fireEvent.doubleClick(screen.getByRole('tab', { name: 'This week' }))
    const input = screen.getByRole('textbox', { name: 'View name' })
    expect(input).toHaveFocus()
    onSelect.mockClear()
    for (const key of ['ArrowLeft', 'ArrowRight', 'Home', 'End']) {
      fireEvent.keyDown(input, { key })
    }
    expect(input).toHaveFocus()
    expect(onSelect).not.toHaveBeenCalled()
    expect(a.onRename).not.toHaveBeenCalled()

    fireEvent.change(input, { target: { value: 'Cette semaine' } })
    fireEvent.keyDown(input, { key: 'Enter' })
    expect(a.onRename).toHaveBeenCalledWith(views[0], 'Cette semaine')
  })

  it('Escape cancels a rename', () => {
    const a = actions()
    render(<ViewTabs views={views} activeViewId="v1" schema={schema} onSelect={vi.fn()} actions={a} />)
    fireEvent.doubleClick(screen.getByRole('tab', { name: 'Archived' }))
    const input = screen.getByRole('textbox', { name: 'View name' })
    fireEvent.change(input, { target: { value: 'Oops' } })
    fireEvent.keyDown(input, { key: 'Escape' })
    expect(a.onRename).not.toHaveBeenCalled()
    expect(screen.getByRole('tab', { name: 'Archived' })).toBeInTheDocument()
  })

  it('has no "..." options button: each tab opens its own menu on right-click', async () => {
    const a = actions()
    const onSelect = vi.fn()
    render(<ViewTabs views={views} activeViewId="v1" schema={schema} onSelect={onSelect} actions={a} />)
    expect(screen.queryByRole('button', { name: /Options for view/ })).toBeNull()

    // The menu acts on the tab it was opened on, not on the open view.
    fireEvent.contextMenu(screen.getByRole('tab', { name: 'Archived' }))
    expect(await screen.findByRole('menuitem', { name: 'Move right' })).toHaveAttribute('aria-disabled', 'true')
    fireEvent.click(screen.getByRole('menuitem', { name: 'Move left' }))
    expect(a.onMove).toHaveBeenCalledWith(views[1], -1)

    fireEvent.contextMenu(screen.getByRole('tab', { name: 'Archived' }))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Duplicate' }))
    expect(a.onDuplicate).toHaveBeenCalledWith(views[1])

    fireEvent.contextMenu(screen.getByRole('tab', { name: 'This week' }))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Delete' }))
    expect(a.onDelete).toHaveBeenCalledWith(views[0])
  })

  it('Rename from the menu keeps its field open and focused', async () => {
    const a = actions()
    const onSelect = vi.fn()
    render(<ViewTabs views={views} activeViewId="v1" schema={schema} onSelect={onSelect} actions={a} />)
    fireEvent.contextMenu(screen.getByRole('tab', { name: 'Archived' }))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Rename' }))
    expect(onSelect).toHaveBeenCalledWith('v2')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    const input = screen.getByRole('textbox', { name: 'View name' })
    expect(input).toHaveFocus()
    expect(a.onRename).not.toHaveBeenCalled()
  })

  it('without management actions a tab has no menu', () => {
    render(<ViewTabs views={views} activeViewId="v1" schema={schema} onSelect={vi.fn()} />)
    fireEvent.contextMenu(screen.getByRole('tab', { name: 'Archived' }))
    expect(screen.queryByRole('menu')).toBeNull()
  })

  it('passes axe-core with the management controls shown', async () => {
    const { container } = render(
      <ViewTabs views={views} activeViewId="v1" schema={schema} onSelect={vi.fn()} actions={actions()} />,
    )
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})
