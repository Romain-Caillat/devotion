import { describe, it, expect, vi, beforeEach } from 'vitest'
import { StrictMode } from 'react'
import { render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router'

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

const passkeySignInOptions = vi.fn()
const passkeySignInRequest = vi.fn()
vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return {
    ApiError: actual.ApiError,
    tooManyAttemptsMessage: actual.tooManyAttemptsMessage,
    getSetupStatus: () => Promise.resolve({ needs_setup: false, passkeys: true }),
    passkeySignInOptions: (...a: unknown[]) => passkeySignInOptions(...a),
    passkeySignInRequest: (...a: unknown[]) => passkeySignInRequest(...a),
  }
})

const getPasskey = vi.fn()
vi.mock('@/lib/webauthn', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/webauthn')>()
  return {
    ...actual,
    passkeysSupported: () => true,
    getPasskey: (...a: unknown[]) => getPasskey(...a),
  }
})

import { LoginRoute } from './LoginRoute'

function Search() {
  return <p data-testid="search">{useLocation().search}</p>
}

function renderAt(url: string) {
  render(
    <StrictMode>
      <MemoryRouter initialEntries={[url]}>
        <Routes>
          <Route
            path="/login"
            element={
              <>
                <LoginRoute />
                <Search />
              </>
            }
          />
          <Route path="/" element={<p>home</p>} />
        </Routes>
      </MemoryRouter>
    </StrictMode>,
  )
}

beforeEach(() => {
  for (const m of [adoptSession, passkeySignInOptions, passkeySignInRequest, getPasskey]) m.mockReset()
  passkeySignInOptions.mockResolvedValue({ ceremonyId: 'c', options: {} })
})

describe('switch account (access/account-menu)', () => {
  it('asks for a passkey of this device at once, exactly once, and signs in', async () => {
    getPasskey.mockResolvedValue({ id: 'cred' })
    passkeySignInRequest.mockResolvedValue({ user: { id: 'u2', email: 'b@example.com' } })
    renderAt('/login?switch=1')
    await waitFor(() => expect(adoptSession).toHaveBeenCalled())
    expect(passkeySignInOptions).toHaveBeenCalledTimes(1)
    expect(getPasskey).toHaveBeenCalledTimes(1)
    expect(await screen.findByText('home')).toBeInTheDocument()
  })

  it('a dismissed request leaves the passkey button, with no error', async () => {
    getPasskey.mockRejectedValue(Object.assign(new Error('no gesture'), { name: 'NotAllowedError' }))
    renderAt('/login?switch=1')
    await waitFor(() => expect(getPasskey).toHaveBeenCalled())
    const button = await screen.findByRole('button', { name: /passkey/i })
    await waitFor(() => expect(button).not.toBeDisabled())
    expect(screen.getByRole('alert')).toBeEmptyDOMElement()
    // A later reload of the sign-in screen does not ask again.
    expect(screen.getByTestId('search')).toBeEmptyDOMElement()
  })

  it('a plain visit to the sign-in screen waits for a click', async () => {
    renderAt('/login')
    await screen.findByRole('button', { name: /passkey/i })
    await new Promise((r) => setTimeout(r, 20))
    expect(getPasskey).not.toHaveBeenCalled()
  })
})
