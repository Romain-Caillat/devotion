import { describe, it, expect, vi, beforeEach } from 'vitest'
import { render, screen, waitFor, act } from '@testing-library/react'

const refreshRequestMock = vi.fn()
const logoutRequestMock = vi.fn()
const registerAuthBridgeMock = vi.fn()

// `refreshAccessToken` is the real module's single-flight wrapper around
// the registered bridge's `refresh`; mirror that so the mount refresh
// runs the provider's own logic.
let bridge: { refresh: () => Promise<string | null>; getAccessToken: () => string | null } | null = null
vi.mock('./api', () => ({
  refreshRequest: (fb?: string) => refreshRequestMock(fb),
  logoutRequest: () => logoutRequestMock(),
  registerAuthBridge: (b: typeof bridge) => {
    bridge = b
    registerAuthBridgeMock(b)
  },
  refreshAccessToken: () => (bridge ? bridge.refresh() : Promise.resolve(null)),
  // Mirrors the real restore: retry while the bridge throws (no answer),
  // settle on a token (ok) or null (refused).
  restoreSessionUntilAnswered: async () => {
    for (;;) {
      try {
        return (await bridge!.refresh()) ? 'ok' : 'refused'
      } catch {
        await new Promise((r) => setTimeout(r, 0))
      }
    }
  },
  beginSessionRestore: () => () => {},
}))

const reloadToMock = vi.fn()
vi.mock('./pageReload', () => ({ reloadTo: (to: string) => reloadToMock(to) }))

import { AuthProvider, useAuth } from './auth'
import { i18n } from '@/i18n'
import { LANGUAGE_STORAGE_KEY } from '@/i18n/config'

function session(id: string) {
  return {
    user: { id, email: `${id}@example.com` },
    access_token: `access-${id}`,
    refresh_token: `refresh-${id}`,
    access_expires_at: '2099-01-01T00:00:00Z',
  }
}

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
  refreshRequestMock.mockReset()
  logoutRequestMock.mockReset()
  reloadToMock.mockReset()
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

  it('silent refresh refused (401) leaves user null without throwing', async () => {
    refreshRequestMock.mockRejectedValueOnce(Object.assign(new Error('no cookie'), { status: 401 }))
    renderProvider()
    await waitFor(() => {
      expect(screen.getByTestId('probe')).toHaveTextContent('anonymous')
    })
  })

  it('a restore that meets a restarting server (502) waits and restores the session', async () => {
    refreshRequestMock
      .mockRejectedValueOnce(Object.assign(new Error('Bad Gateway'), { status: 502 }))
      .mockRejectedValueOnce(new TypeError('Failed to fetch'))
      .mockResolvedValueOnce({
        user: { id: 'u-5', email: 'lina@example.com' },
        access_token: 'access-5',
        refresh_token: 'refresh-5',
        access_expires_at: '2099-01-01T00:00:00Z',
      })
    const seen: string[] = []
    render(
      <AuthProvider>
        <Probe onState={(s) => seen.push(s.user ? 'user' : s.isAuthenticating ? 'loading' : 'anonymous')} />
      </AuthProvider>,
    )
    await waitFor(() => {
      expect(screen.getByTestId('probe')).toHaveTextContent('user:lina@example.com')
    })
    expect(refreshRequestMock).toHaveBeenCalledTimes(3)
    // Never shown signed out on the way.
    expect(seen).not.toContain('anonymous')
  })

  it('adopts the token another tab of the same account just refreshed', async () => {
    refreshRequestMock.mockResolvedValueOnce({
      user: { id: 'u-6', email: 'lina@example.com' },
      access_token: 'access-6',
      refresh_token: 'refresh-6',
      access_expires_at: '2099-01-01T00:00:00Z',
    })
    renderProvider()
    await waitFor(() => expect(lastState?.isAuthenticated).toBe(true))
    expect(bridge!.getAccessToken()).toBe('access-6')
    const otherTab = new BroadcastChannel('devotion-auth-session')
    try {
      otherTab.postMessage({ type: 'refreshed', userId: 'someone-else', accessToken: 'foreign' })
      otherTab.postMessage({ type: 'refreshed', userId: 'u-6', accessToken: 'access-7' })
      await waitFor(() => expect(bridge!.getAccessToken()).toBe('access-7'))
    } finally {
      otherTab.close()
    }
  })

  it('a transient refresh failure after sign-in keeps the user signed in', async () => {
    refreshRequestMock.mockResolvedValueOnce({
      user: { id: 'u-8', email: 'lina@example.com' },
      access_token: 'access-8',
      refresh_token: 'refresh-8',
      access_expires_at: '2099-01-01T00:00:00Z',
    })
    renderProvider()
    await waitFor(() => expect(lastState?.isAuthenticated).toBe(true))
    refreshRequestMock.mockRejectedValueOnce(Object.assign(new Error('Gateway Timeout'), { status: 504 }))
    await expect(bridge!.refresh()).rejects.toThrow()
    expect(lastState?.isAuthenticated).toBe(true)
    expect(bridge!.getAccessToken()).toBe('access-8')
  })

  it('signing out ends the server session, then reloads onto the sign-in screen', async () => {
    refreshRequestMock.mockResolvedValueOnce(session('u-3'))
    logoutRequestMock.mockResolvedValueOnce(undefined)
    renderProvider()
    await waitFor(() => expect(lastState?.isAuthenticated).toBe(true))
    await act(async () => {
      await lastState!.logout()
    })
    expect(logoutRequestMock).toHaveBeenCalled()
    expect(bridge!.getAccessToken()).toBeNull()
    expect(reloadToMock).toHaveBeenCalledWith('/login')
  })

  it('stays signed in, and says so, when the server cannot end the session', async () => {
    // Only the server clears the sign-in cookie: reloading anyway would
    // sign the same account back in on the next page.
    refreshRequestMock.mockResolvedValueOnce(session('u-3'))
    logoutRequestMock.mockRejectedValueOnce(Object.assign(new Error('Bad Gateway'), { status: 502 }))
    renderProvider()
    await waitFor(() => expect(lastState?.isAuthenticated).toBe(true))
    await act(async () => {
      await expect(lastState!.logout()).rejects.toThrow()
    })
    expect(reloadToMock).not.toHaveBeenCalled()
    expect(lastState?.isAuthenticated).toBe(true)
    expect(bridge!.getAccessToken()).toBe('access-u-3')
  })

  it('a session the server already ended counts as signed out', async () => {
    refreshRequestMock.mockResolvedValueOnce(session('u-3'))
    logoutRequestMock.mockRejectedValueOnce(Object.assign(new Error('Unauthorized'), { status: 401 }))
    renderProvider()
    await waitFor(() => expect(lastState?.isAuthenticated).toBe(true))
    await act(async () => {
      await lastState!.logout()
    })
    expect(reloadToMock).toHaveBeenCalledWith('/login')
  })

  it('switching account lands on the sign-in screen that asks for a passkey at once', async () => {
    refreshRequestMock.mockResolvedValueOnce(session('u-3'))
    logoutRequestMock.mockResolvedValueOnce(undefined)
    renderProvider()
    await waitFor(() => expect(lastState?.isAuthenticated).toBe(true))
    await act(async () => {
      await lastState!.logout({ switchAccount: true })
    })
    expect(reloadToMock).toHaveBeenCalledWith('/login?switch=1')
  })

  it('a tab leaves for the sign-in screen when another tab signs out', async () => {
    refreshRequestMock.mockResolvedValueOnce(session('u-9'))
    renderProvider()
    await waitFor(() => expect(lastState?.isAuthenticated).toBe(true))
    const otherTab = new BroadcastChannel('devotion-auth-session')
    try {
      otherTab.postMessage({ type: 'signed-out' })
      await waitFor(() => expect(reloadToMock).toHaveBeenCalledWith('/login'))
    } finally {
      otherTab.close()
    }
  })

  it('a renewal that answers with another account starts over instead of adopting it', async () => {
    refreshRequestMock.mockResolvedValueOnce(session('u-a'))
    renderProvider()
    await waitFor(() => expect(lastState?.isAuthenticated).toBe(true))
    refreshRequestMock.mockResolvedValueOnce(session('u-b'))
    await act(async () => {
      await bridge!.refresh()
    })
    expect(lastState?.user?.id).not.toBe('u-b')
    expect(bridge!.getAccessToken()).toBeNull()
    expect(reloadToMock).toHaveBeenCalledWith('/')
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

describe('account language (polish-errors-lang)', () => {
  it('shows the language chosen on the account once signed in, and keeps it on this device', async () => {
    await act(() => i18n.changeLanguage('en'))
    refreshRequestMock.mockResolvedValueOnce({
      ...session('u-lang'),
      user: { id: 'u-lang', email: 'lina@example.com', language: 'fr' },
    })
    try {
      renderProvider()
      await waitFor(() => expect(i18n.language).toBe('fr'))
      expect(localStorage.getItem(LANGUAGE_STORAGE_KEY)).toBe('fr')
    } finally {
      await act(() => i18n.changeLanguage('en'))
      localStorage.removeItem(LANGUAGE_STORAGE_KEY)
    }
  })

  it('leaves the device language alone when the account has none', async () => {
    await act(() => i18n.changeLanguage('en'))
    refreshRequestMock.mockResolvedValueOnce(session('u-none'))
    renderProvider()
    await waitFor(() => expect(screen.getByTestId('probe')).toHaveTextContent('user:u-none@example.com'))
    expect(i18n.language).toBe('en')
  })
})
