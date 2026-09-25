import { describe, it, expect, vi, beforeEach } from 'vitest'
import { render, screen, waitFor, act } from '@testing-library/react'

const loginRequestMock = vi.fn()
const refreshRequestMock = vi.fn()
const logoutRequestMock = vi.fn()
const registerAuthBridgeMock = vi.fn()

// `refreshAccessToken` is the real module's single-flight wrapper around
// the registered bridge's `refresh`; mirror that so the mount refresh
// runs the provider's own logic.
let bridge: { refresh: () => Promise<string | null> } | null = null
vi.mock('./api', () => ({
  loginRequest: (email: string, pw: string) => loginRequestMock(email, pw),
  refreshRequest: (fb?: string) => refreshRequestMock(fb),
  logoutRequest: () => logoutRequestMock(),
  registerAuthBridge: (b: typeof bridge) => {
    bridge = b
    registerAuthBridgeMock(b)
  },
  refreshAccessToken: () => (bridge ? bridge.refresh() : Promise.resolve(null)),
  beginSessionRestore: () => () => {},
}))

import { AuthProvider, useAuth } from './auth'

function Probe({ onState }: { onState: (s: ReturnType<typeof useAuth>) => void }) {
  const state = useAuth()
  onState(state)
  return (
    <div data-testid="probe">
      {state.user ? `user:${state.user.email}` : 'anonymous'}
      {state.isAuthenticating ? ' loading' : ''}
      {state.error ? ` err:${state.error}` : ''}
    </div>
  )
}

let lastState: ReturnType<typeof useAuth> | null = null

beforeEach(() => {
  loginRequestMock.mockReset()
  refreshRequestMock.mockReset()
  logoutRequestMock.mockReset()
  registerAuthBridgeMock.mockReset()
  lastState = null
})

function renderProvider() {
  return render(
    <AuthProvider>
      <Probe
        onState={(s) => {
          lastState = s
        }}
      />
    </AuthProvider>,
  )
}

describe('AuthProvider (Story 4.1)', () => {
  it('silent refresh on mount populates user when cookie is valid', async () => {
    refreshRequestMock.mockResolvedValueOnce({
      user: { id: 'u-1', email: 'lina@example.com' },
      access_token: 'access-1',
      refresh_token: 'refresh-1',
      access_expires_at: '2099-01-01T00:00:00Z',
    })
    renderProvider()
    await waitFor(() => {
      expect(screen.getByTestId('probe')).toHaveTextContent('user:lina@example.com')
    })
  })

  it('silent refresh failure leaves user null without throwing', async () => {
    refreshRequestMock.mockRejectedValueOnce(new Error('no cookie'))
    renderProvider()
    await waitFor(() => {
      expect(screen.getByTestId('probe')).toHaveTextContent('anonymous')
    })
  })

  it('login() updates user + accessToken on success', async () => {
    refreshRequestMock.mockRejectedValueOnce(new Error('no cookie'))
    loginRequestMock.mockResolvedValueOnce({
      user: { id: 'u-2', email: 'rom@example.com' },
      access_token: 'access-2',
      refresh_token: 'refresh-2',
      access_expires_at: '2099-01-01T00:00:00Z',
    })
    renderProvider()
    await waitFor(() => {
      expect(lastState?.user).toBeNull()
    })
    await act(async () => {
      await lastState!.login('rom@example.com', 'pw12345678')
    })
    expect(lastState?.user?.email).toBe('rom@example.com')
    expect(lastState?.isAuthenticated).toBe(true)
  })

  it('login() sets error state on failure', async () => {
    refreshRequestMock.mockRejectedValueOnce(new Error('no cookie'))
    loginRequestMock.mockRejectedValueOnce(new Error('Invalid email or password.'))
    renderProvider()
    await waitFor(() => {
      expect(lastState?.user).toBeNull()
    })
    await act(async () => {
      await expect(
        lastState!.login('lina@example.com', 'wrong'),
      ).rejects.toThrow()
    })
    expect(lastState?.error).toMatch(/invalid/i)
    expect(lastState?.user).toBeNull()
  })

  it('logout() clears user + dispatches redirect event', async () => {
    refreshRequestMock.mockResolvedValueOnce({
      user: { id: 'u-3', email: 'rom@example.com' },
      access_token: 'access-3',
      refresh_token: 'refresh-3',
      access_expires_at: '2099-01-01T00:00:00Z',
    })
    logoutRequestMock.mockResolvedValueOnce(undefined)
    const eventSpy = vi.fn()
    window.addEventListener('auth-redirect-to-login', eventSpy)
    try {
      renderProvider()
      await waitFor(() => {
        expect(lastState?.isAuthenticated).toBe(true)
      })
      await act(async () => {
        await lastState!.logout()
      })
      expect(lastState?.user).toBeNull()
      expect(eventSpy).toHaveBeenCalled()
    } finally {
      window.removeEventListener('auth-redirect-to-login', eventSpy)
    }
  })

  it('access token is never written to localStorage', async () => {
    refreshRequestMock.mockResolvedValueOnce({
      user: { id: 'u-4', email: 'lina@example.com' },
      access_token: 'super-secret-access-token',
      refresh_token: 'refresh-4',
      access_expires_at: '2099-01-01T00:00:00Z',
    })
    // Spy on localStorage.setItem so any write attempt is captured.
    const setItemSpy = vi.spyOn(Storage.prototype, 'setItem')
    try {
      renderProvider()
      await waitFor(() => {
        expect(lastState?.isAuthenticated).toBe(true)
      })
      // No setItem call should have written the access token.
      const writtenWithToken = setItemSpy.mock.calls.some(
        (call) =>
          typeof call[1] === 'string' &&
          call[1].includes('super-secret-access-token'),
      )
      expect(writtenWithToken).toBe(false)
    } finally {
      setItemSpy.mockRestore()
    }
  })
})
