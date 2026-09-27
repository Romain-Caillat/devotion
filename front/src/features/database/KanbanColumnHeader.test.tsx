import { describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'

import type { SelectOption } from '@/lib/types'
import { KanbanColumnHeader } from './KanbanColumnHeader'
import { editedOptions } from './kanbanOptions'

const todo: SelectOption = { id: 'o1', name: 'Todo', color: 'blue' }

function renderHeader(onEditOption: ((next: SelectOption | null) => void) | undefined = vi.fn(), option: SelectOption | null = todo) {
  render(
    <KanbanColumnHeader
      option={option}
      label={option?.name ?? '(no value)'}
      headingId="h"
      colorClass=""
      count={2}
      onAddEntry={vi.fn()}
      onEditOption={onEditOption}
    />,
  )
  const header = screen.getByText(option?.name ?? '(no value)').parentElement as HTMLElement
  return { onEditOption, header }
}

describe('KanbanColumnHeader menu (platform/unify-item-menus)', () => {
  it('Rename edits the option name in place', async () => {
    const { onEditOption, header } = renderHeader()
    fireEvent.contextMenu(header)
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Rename' }))
    const field = await screen.findByRole('textbox', { name: 'Option name' })
    await waitFor(() => expect(field).toHaveFocus())
    fireEvent.change(field, { target: { value: 'Backlog' } })
    fireEvent.keyDown(field, { key: 'Enter' })
    expect(onEditOption).toHaveBeenCalledWith({ ...todo, name: 'Backlog' })
  })

  it('Color picks a new colour from the submenu', async () => {
    const { onEditOption, header } = renderHeader()
    fireEvent.contextMenu(header)
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Color' }))
    fireEvent.click(await screen.findByRole('menuitemradio', { name: 'Green' }))
    expect(onEditOption).toHaveBeenCalledWith({ ...todo, color: 'green' })
  })

  it('Delete option asks first, then deletes', async () => {
    const { onEditOption, header } = renderHeader()
    header.focus()
    fireEvent.keyDown(header, { key: 'F10', shiftKey: true })
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete option' }))
    expect(onEditOption).not.toHaveBeenCalled()
    expect(await screen.findByText(/move to a separate "\(orphan\)" column/)).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }))
    expect(onEditOption).toHaveBeenCalledWith(null)
  })

  it('the "(no value)" column and a read-only board have no menu', () => {
    const { header } = renderHeader(vi.fn(), null)
    expect(header).not.toHaveAttribute('tabindex')
    fireEvent.contextMenu(header)
    expect(screen.queryByRole('menu')).toBeNull()
  })

  it('editedOptions replaces or removes one option and keeps the order', () => {
    const list: SelectOption[] = [todo, { id: 'o2', name: 'Done' }]
    expect(editedOptions(list, 'o1', { ...todo, name: 'Next' }).map((o) => o.name)).toEqual(['Next', 'Done'])
    expect(editedOptions(list, 'o1', null)).toEqual([{ id: 'o2', name: 'Done' }])
  })
})
