import { describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'

import { ItemMenuItem } from '@/components/ui/item-menu'
import { SettingsItemRow } from './SettingsItemRow'

function renderRow(onSave = vi.fn().mockResolvedValue(true), onExtra = vi.fn()) {
  render(
    <ul>
      <SettingsItemRow
        name="Old phone"
        detail="Trusted · Paired"
        rename={{ label: 'Device name', onSave }}
        menuItems={<ItemMenuItem onClick={onExtra}>New link</ItemMenuItem>}
        primary={<button type="button">Revoke</button>}
      />
    </ul>,
  )
  return { onSave, onExtra, row: screen.getByText('Old phone').closest('li')! }
}

describe('SettingsItemRow', () => {
  it('keeps the primary action visible and moves Rename into the row menu', async () => {
    const { row, onExtra } = renderRow()
    expect(screen.getByRole('button', { name: 'Revoke' })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Rename' })).toBeNull()
    fireEvent.contextMenu(row)
    expect(await screen.findByRole('menuitem', { name: 'Rename' })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('menuitem', { name: 'New link' }))
    expect(onExtra).toHaveBeenCalled()
  })

  it('Rename opens a focused field that saves the trimmed name on Enter', async () => {
    const { row, onSave } = renderRow()
    fireEvent.contextMenu(row)
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Rename' }))
    const field = await screen.findByRole('textbox', { name: 'Device name' })
    // Focus stays in the field after the menu closes (a blur would
    // save the name untouched and close it).
    await waitFor(() => expect(field).toHaveFocus())
    fireEvent.change(field, { target: { value: '  New phone ' } })
    fireEvent.keyDown(field, { key: 'Enter' })
    await waitFor(() => expect(onSave).toHaveBeenCalledWith('New phone'))
    await waitFor(() => expect(screen.queryByRole('textbox')).toBeNull())
  })

  it('the row is focusable and opens its menu with Shift+F10', async () => {
    const { row } = renderRow()
    expect(row).toHaveAttribute('tabindex', '0')
    row.focus()
    fireEvent.keyDown(row, { key: 'F10', shiftKey: true })
    expect(await screen.findByRole('menuitem', { name: 'Rename' })).toBeInTheDocument()
  })

  it('Escape cancels the rename without saving', async () => {
    const { row, onSave } = renderRow()
    fireEvent.contextMenu(row)
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Rename' }))
    const field = await screen.findByRole('textbox', { name: 'Device name' })
    fireEvent.change(field, { target: { value: 'Other' } })
    fireEvent.keyDown(field, { key: 'Escape' })
    expect(onSave).not.toHaveBeenCalled()
    expect(screen.getByText('Old phone')).toBeInTheDocument()
  })
})
