import { describe, it, expect, vi, beforeEach } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'

const logout = vi.fn()
let user: { id: string; email: string; name?: string | null } | null = null
vi.mock('@/lib/auth', () => ({
  useAuth: () => ({ user, logout }),
}))

const hasUnsentChanges = vi.fn()
const trySendingUnsentChanges = vi.fn()
vi.mock('@/lib/unsentChanges', () => ({
  hasUnsentChanges: () => hasUnsentChanges(),
  trySendingUnsentChanges: () => trySendingUnsentChanges(),
}))

const toastError = vi.fn()
vi.mock('sonner', () => ({ toast: { error: (...a: unknown[]) => toastError(...a) } }))

import { AccountMenu } from './AccountMenu'

function renderMenu(onOpenSettings = vi.fn()) {
  render(<AccountMenu onOpenSettings={onOpenSettings} />)
  return onOpenSettings
}

function openMenu(name: RegExp) {
  fireEvent.click(screen.getByRole('button', { name }))
}

beforeEach(() => {
  logout.mockReset().mockResolvedValue(undefined)
  toastError.mockReset()
  hasUnsentChanges.mockReset().mockReturnValue(false)
  trySendingUnsentChanges.mockReset().mockResolvedValue(undefined)
  user = { id: 'u1', email: 'lina@example.com', name: 'Lina' }
})

describe('AccountMenu (access/account-menu)', () => {
  it('shows who is signed in, and their email in the menu', () => {
    const onOpenSettings = renderMenu()
    openMenu(/lina's account/i)
    expect(screen.getByText('lina@example.com')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('menuitem', { name: /settings/i }))
    expect(onOpenSettings).toHaveBeenCalled()
  })

  it('names the original owner, who has no name, by their email', () => {
    user = { id: 'u0', email: 'owner@example.com', name: null }
    renderMenu()
    expect(screen.getByRole('button', { name: /owner@example.com's account/i })).toBeInTheDocument()
  })

  it('signs out straight away when every change reached the server', async () => {
    renderMenu()
    openMenu(/lina's account/i)
    fireEvent.click(screen.getByRole('menuitem', { name: /sign out/i }))
    await waitFor(() => expect(logout).toHaveBeenCalledWith({ switchAccount: false }))
    expect(trySendingUnsentChanges).toHaveBeenCalled()
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
  })

  it('switch account signs out towards the passkey request', async () => {
    renderMenu()
    openMenu(/lina's account/i)
    fireEvent.click(screen.getByRole('menuitem', { name: /switch account/i }))
    await waitFor(() => expect(logout).toHaveBeenCalledWith({ switchAccount: true }))
  })

  it('warns before signing out with changes the server has not received; cancel keeps the session', async () => {
    hasUnsentChanges.mockReturnValue(true)
    renderMenu()
    openMenu(/lina's account/i)
    fireEvent.click(screen.getByRole('menuitem', { name: /sign out/i }))
    const dialog = await screen.findByRole('alertdialog')
    expect(dialog).toHaveTextContent(/not been sent/i)
    fireEvent.click(screen.getByRole('button', { name: /cancel/i }))
    await waitFor(() => expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument())
    expect(logout).not.toHaveBeenCalled()
  })

  it('says so, and lets you try again, when the server cannot sign you out', async () => {
    logout.mockRejectedValueOnce(new Error('offline'))
    renderMenu()
    openMenu(/lina's account/i)
    fireEvent.click(screen.getByRole('menuitem', { name: /sign out/i }))
    await waitFor(() => expect(toastError).toHaveBeenCalledWith(expect.stringMatching(/still signed in/i)))
    expect(screen.getByRole('button', { name: /lina's account/i })).not.toBeDisabled()
  })

  it('signs out anyway once confirmed', async () => {
    hasUnsentChanges.mockReturnValue(true)
    renderMenu()
    openMenu(/lina's account/i)
    fireEvent.click(screen.getByRole('menuitem', { name: /switch account/i }))
    fireEvent.click(await screen.findByRole('button', { name: /switch account anyway/i }))
    await waitFor(() => expect(logout).toHaveBeenCalledWith({ switchAccount: true }))
  })
})
