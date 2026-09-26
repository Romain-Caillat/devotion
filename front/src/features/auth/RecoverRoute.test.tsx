import { describe, it, expect, vi, beforeEach } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'

const adoptSession = vi.fn()
vi.mock('@/lib/auth', () => ({
  useAuth: () => ({
    user: null,
    isAuthenticating: false,
    isAuthenticated: false,
    error: null,
    adoptSession,
    logout: vi.fn(),
  }),
}))

const beginRecoveryRequest = vi.fn()
const finishRecoveryRequest = vi.fn()
vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return {
    ApiError: actual.ApiError,
    tooManyAttemptsMessage: actual.tooManyAttemptsMessage,
    beginRecoveryRequest: (...a: unknown[]) => beginRecoveryRequest(...a),
    finishRecoveryRequest: (...a: unknown[]) => finishRecoveryRequest(...a),
  }
})

const createPasskey = vi.fn()
vi.mock('@/lib/webauthn', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/webauthn')>()
  return {
    ...actual,
    passkeysSupported: () => true,
    createPasskey: (...a: unknown[]) => createPasskey(...a),
  }
})

import { ApiError } from '@/lib/api'
import { RecoverRoute } from './RecoverRoute'

const session = {
  user: { id: 'u', email: 'me@example.com' },
  access_token: 'a',
  refresh_token: 'r',
  access_expires_at: '2026-01-01T00:00:00Z',
}

function renderAt(path: string) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route path="/recover" element={<RecoverRoute />} />
        <Route path="/" element={<p>home</p>} />
      </Routes>
    </MemoryRouter>,
  )
}

const createButton = () => screen.getByRole('button', { name: /create a new passkey/i })

beforeEach(() => {
  adoptSession.mockReset()
  beginRecoveryRequest.mockReset()
  finishRecoveryRequest.mockReset()
  createPasskey.mockReset()
})

describe('RecoverRoute (access/sign-in-without-password)', () => {
  it('registers a new passkey from the link and lands signed in', async () => {
    beginRecoveryRequest.mockResolvedValue({ email: 'me@example.com', ceremonyId: 'c', options: { publicKey: {} } })
    createPasskey.mockResolvedValue({ id: 'cred' })
    finishRecoveryRequest.mockResolvedValue(session)
    renderAt('/recover?token=secret-from-the-server')
    // Nothing is asked of the server before the click that allows the prompt.
    expect(beginRecoveryRequest).not.toHaveBeenCalled()
    fireEvent.click(createButton())
    await waitFor(() => expect(screen.getByText('home')).toBeInTheDocument())
    expect(beginRecoveryRequest).toHaveBeenCalledWith('secret-from-the-server')
    expect(finishRecoveryRequest).toHaveBeenCalledWith('c', { id: 'cred' })
    expect(adoptSession).toHaveBeenCalledWith(session)
  })

  it('a spent or expired link says so and signs nobody in', async () => {
    beginRecoveryRequest.mockRejectedValue(
      new ApiError('INVALID_RECOVERY_LINK', 'INVALID_RECOVERY_LINK', undefined, 401),
    )
    renderAt('/recover?token=used')
    fireEvent.click(createButton())
    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent(/already used, has expired/i))
    expect(createPasskey).not.toHaveBeenCalled()
    expect(adoptSession).not.toHaveBeenCalled()
  })

  it('a link without its secret cannot start', () => {
    renderAt('/recover')
    expect(createButton()).toBeDisabled()
    expect(screen.getByRole('alert')).toHaveTextContent(/incomplete/i)
  })
})
