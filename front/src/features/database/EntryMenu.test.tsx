import { describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'

import { EntryMenu } from './EntryMenu'
import type { Block } from '@/lib/types'

const entry: Block = {
  id: 'e1',
  type: 'page',
  parentId: 'col-1',
  sortOrder: 0,
  version: 1,
  properties: { title: 'Pay rent' },
  encryptionTier: 4,
  alive: true,
  createdBy: null,
  updatedBy: null,
  createdAt: '2026-09-01T00:00:00Z',
  updatedAt: '2026-09-01T00:00:00Z',
}

function card() {
  return <div tabIndex={0}>Pay rent</div>
}

function openMenu() {
  fireEvent.contextMenu(screen.getByText('Pay rent'))
}

describe('EntryMenu', () => {
  it('Open and Duplicate hand the entry to their callbacks', async () => {
    const onOpen = vi.fn()
    const onDuplicate = vi.fn()
    render(<EntryMenu entry={entry} render={card()} onOpen={onOpen} onDuplicate={onDuplicate} />)
    openMenu()
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Open' }))
    expect(onOpen).toHaveBeenCalledWith(entry)
    openMenu()
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Duplicate' }))
    expect(onDuplicate).toHaveBeenCalledWith(entry)
  })

  it('Delete asks first, and Cancel keeps the entry', async () => {
    const onDelete = vi.fn()
    render(<EntryMenu entry={entry} render={card()} onDelete={onDelete} />)
    openMenu()
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete' }))
    const dialog = await screen.findByRole('alertdialog')
    expect(dialog).toHaveTextContent('"Pay rent" moves to the trash.')
    expect(onDelete).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(onDelete).not.toHaveBeenCalled()

    openMenu()
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Delete' }))
    expect(onDelete).toHaveBeenCalledWith(entry)
  })

  it('shows only the items it has callbacks for, plus the extra ones', async () => {
    render(
      <EntryMenu entry={entry} render={card()} onOpen={vi.fn()}>
        <span role="menuitem">Remove date</span>
      </EntryMenu>,
    )
    openMenu()
    await screen.findByRole('menu')
    expect(screen.getAllByRole('menuitem').map((i) => i.textContent)).toEqual([
      'Open',
      'Remove date',
    ])
  })

  it('disabled: no menu', () => {
    render(<EntryMenu entry={entry} render={card()} onOpen={vi.fn()} disabled />)
    openMenu()
    expect(screen.queryByRole('menu')).toBeNull()
  })
})
