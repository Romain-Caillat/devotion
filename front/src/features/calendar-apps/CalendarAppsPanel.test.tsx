import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createAppPassword, listAppPasswords, revokeAppPassword } from '@/lib/api'
import { CalendarAppsPanel } from './CalendarAppsPanel'

vi.mock('@/lib/api', async (importOriginal) => ({
  ...(({ ApiError, tooManyAttemptsMessage }) => ({ ApiError, tooManyAttemptsMessage }))(
    await importOriginal<typeof import('@/lib/api')>(),
  ),
  listAppPasswords: vi.fn(),
  createAppPassword: vi.fn(),
  revokeAppPassword: vi.fn(),
}))

vi.mock('@/lib/auth', () => ({
  useAuth: () => ({ user: { id: 'u1', email: 'me@example.test' } }),
}))

vi.mock('sonner', () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}))

describe('CalendarAppsPanel', () => {
  beforeEach(() => {
    vi.mocked(listAppPasswords).mockReset()
    vi.mocked(createAppPassword).mockReset()
    vi.mocked(revokeAppPassword).mockReset()
  })

  it('shows the connection details and a new password once', async () => {
    vi.mocked(listAppPasswords).mockResolvedValue([])
    vi.mocked(createAppPassword).mockResolvedValue({
      id: 'p1',
      name: 'iPhone',
      createdAt: '2026-09-25T10:00:00Z',
      lastUsedAt: null,
      password: 'secret-app-password',
    })
    render(<CalendarAppsPanel />)

    expect(await screen.findByText('No app connected yet.')).toBeInTheDocument()
    expect(screen.getByText(`${window.location.origin}/dav/`)).toBeInTheDocument()
    expect(screen.getByText('me@example.test')).toBeInTheDocument()

    fireEvent.change(screen.getByLabelText('App name'), { target: { value: ' iPhone ' } })
    fireEvent.click(screen.getByRole('button', { name: 'Create password' }))
    await waitFor(() => expect(createAppPassword).toHaveBeenCalledWith('iPhone'))
    expect(await screen.findByText('secret-app-password')).toBeInTheDocument()
    expect(screen.getByText(/will not be shown/i)).toBeInTheDocument()
  })

  it('revokes a password', async () => {
    vi.mocked(listAppPasswords).mockResolvedValue([
      { id: 'p1', name: 'Mac', createdAt: '2026-09-01T10:00:00Z', lastUsedAt: null },
    ])
    vi.mocked(revokeAppPassword).mockResolvedValue(undefined)
    render(<CalendarAppsPanel />)

    fireEvent.click(await screen.findByRole('button', { name: 'Revoke Mac' }))
    await waitFor(() => expect(revokeAppPassword).toHaveBeenCalledWith('p1'))
    expect(await screen.findByText('No app connected yet.')).toBeInTheDocument()
  })
})
