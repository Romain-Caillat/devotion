import { describe, expect, it, vi, beforeEach } from 'vitest'
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { i18n } from '@/i18n'

import type { Block } from '@/lib/types'
import { listTrashedPages, permanentDeleteBlock, restorePage } from '@/lib/api'
import { TrashView } from './TrashView'

vi.mock('@/lib/api', () => ({
  listTrashedPages: vi.fn(),
  restorePage: vi.fn(),
  permanentDeleteBlock: vi.fn(),
}))
vi.mock('sonner', () => ({ toast: Object.assign(vi.fn(), { success: vi.fn(), error: vi.fn() }) }))

const page = {
  id: 'p1',
  type: 'page',
  parentId: null,
  sortOrder: 0,
  version: 1,
  properties: { title: 'Old notes' },
  encryptionTier: 4,
  alive: false,
  createdBy: null,
  updatedBy: null,
  createdAt: '2026-09-01T00:00:00Z',
  updatedAt: '2026-09-01T00:00:00Z',
} as Block

async function openRowMenu() {
  const title = await screen.findByText('Old notes')
  fireEvent.contextMenu(title.closest('li')!)
}

describe('TrashView row menu', () => {
  beforeEach(() => {
    vi.mocked(listTrashedPages).mockResolvedValue([page])
    vi.mocked(restorePage).mockResolvedValue({ ...page, alive: true })
    vi.mocked(permanentDeleteBlock).mockResolvedValue(undefined)
  })

  it('keeps the inline Restore and Delete buttons', async () => {
    render(<TrashView />)
    expect(await screen.findByRole('button', { name: 'Restore Old notes' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Delete Old notes permanently' })).toBeInTheDocument()
  })

  it('Restore from the row menu restores the page', async () => {
    const onRestored = vi.fn()
    render(<TrashView onRestored={onRestored} />)
    await openRowMenu()
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Restore' }))
    await waitFor(() => expect(restorePage).toHaveBeenCalledWith('p1'))
    await waitFor(() => expect(onRestored).toHaveBeenCalled())
  })

  it('Delete permanently asks first, then deletes', async () => {
    render(<TrashView />)
    await openRowMenu()
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete permanently' }))
    expect(permanentDeleteBlock).not.toHaveBeenCalled()
    fireEvent.click(await screen.findByRole('button', { name: 'Delete' }))
    await waitFor(() => expect(permanentDeleteBlock).toHaveBeenCalledWith('p1'))
  })

  it('the row is focusable and opens its menu with Shift+F10', async () => {
    render(<TrashView />)
    const row = (await screen.findByText('Old notes')).closest('li')!
    expect(row).toHaveAttribute('tabindex', '0')
    row.focus()
    fireEvent.keyDown(row, { key: 'F10', shiftKey: true })
    expect(await screen.findByRole('menuitem', { name: 'Restore' })).toBeInTheDocument()
  })
})

// platform/translate-the-interface — French agrees the words around the
// block's noun with its gender, so each kind has its own sentence.
describe('TrashView in French', () => {
  it('agrees the deletion date and the confirmation with the kind of block', async () => {
    const dashboard = {
      ...page,
      id: 'd1',
      type: 'dashboard',
      properties: { title: 'Maison' },
      updatedAt: new Date(Date.now() - 3 * 86_400_000).toISOString(),
    } as Block
    vi.mocked(listTrashedPages).mockResolvedValue([dashboard])
    await act(() => i18n.changeLanguage('fr'))
    render(<TrashView />)
    expect(await screen.findByText('Supprimé il y a 3 jours')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Supprimer définitivement Maison' }))
    expect(
      await screen.findByText('Supprimer définitivement le tableau de bord ?'),
    ).toBeInTheDocument()
  })
})
