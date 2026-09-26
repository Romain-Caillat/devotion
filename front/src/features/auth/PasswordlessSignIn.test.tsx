import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'

const adoptSession = vi.fn()
vi.mock('@/lib/auth', () => ({
  useAuth: () => ({
    user: null,
    isAuthenticating: false,
    isAuthenticated: false,
    error: null,
    login: vi.fn(),
    adoptSession,
    logout: vi.fn(),
  }),
}))

const passkeySignInOptions = vi.fn()
const passkeySignInRequest = vi.fn()
const createDeviceSignInRequest = vi.fn()
const collectDeviceSignInRequest = vi.fn()
vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return {
    ApiError: actual.ApiError,
    tooManyAttemptsMessage: actual.tooManyAttemptsMessage,
    passkeySignInOptions: (...a: unknown[]) => passkeySignInOptions(...a),
    passkeySignInRequest: (...a: unknown[]) => passkeySignInRequest(...a),
    createDeviceSignInRequest: (...a: unknown[]) => createDeviceSignInRequest(...a),
    collectDeviceSignInRequest: (...a: unknown[]) => collectDeviceSignInRequest(...a),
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

import { LoginForm } from './LoginForm'
import { COLLECT_INTERVAL_MS } from './AskDeviceSignIn'

const session = {
  user: { id: 'u', email: 'me@example.com' },
  access_token: 'a',
  refresh_token: 'r',
  access_expires_at: '2026-01-01T00:00:00Z',
}

function renderLogin(onSuccess = vi.fn()) {
  render(
    <MemoryRouter initialEntries={['/login']}>
      <Routes>
        <Route path="/login" element={<LoginForm onSuccess={onSuccess} />} />
        <Route path="/device" element={<p>wall</p>} />
      </Routes>
    </MemoryRouter>,
  )
  return onSuccess
}

beforeEach(() => {
  for (const m of [
    adoptSession,
    passkeySignInOptions,
    passkeySignInRequest,
    createDeviceSignInRequest,
    collectDeviceSignInRequest,
    getPasskey,
  ]) {
    m.mockReset()
  }
  try {
    localStorage.clear()
  } catch {
    // No storage in this environment.
  }
})

afterEach(() => {
  vi.useRealTimers()
})

describe('passkey sign-in (access/sign-in-without-password)', () => {
  it('signs in with a passkey, no email typed', async () => {
    passkeySignInOptions.mockResolvedValue({ ceremonyId: 'c', options: { publicKey: {} } })
    getPasskey.mockResolvedValue({ id: 'cred' })
    passkeySignInRequest.mockResolvedValue(session)
    const onSuccess = renderLogin()
    fireEvent.click(screen.getByRole('button', { name: /use a passkey/i }))
    await waitFor(() => expect(onSuccess).toHaveBeenCalled())
    expect(passkeySignInRequest).toHaveBeenCalledWith('c', { id: 'cred' })
    expect(adoptSession).toHaveBeenCalledWith(session)
  })

  it('a refused passkey leaves the visitor signed out, with a way forward', async () => {
    passkeySignInOptions.mockResolvedValue({ ceremonyId: 'c', options: { publicKey: {} } })
    getPasskey.mockResolvedValue({ id: 'cred' })
    passkeySignInRequest.mockRejectedValue(new Error('401'))
    const onSuccess = renderLogin()
    fireEvent.click(screen.getByRole('button', { name: /use a passkey/i }))
    await waitFor(() =>
      expect(screen.getByRole('alert')).toHaveTextContent(/not accepted.*ask one of your devices/i),
    )
    expect(onSuccess).not.toHaveBeenCalled()
    expect(adoptSession).not.toHaveBeenCalled()
  })
})

describe('asking another device (access/sign-in-without-password)', () => {
  const expiresSoon = () => new Date(Date.now() + 5 * 60_000).toISOString()

  async function askFor(email: string) {
    fireEvent.click(screen.getByRole('button', { name: /ask one of your devices/i }))
    fireEvent.change(screen.getByLabelText(/email of your account/i), { target: { value: email } })
    fireEvent.click(screen.getByRole('button', { name: /send the request/i }))
    await screen.findByTestId('device-request-waiting')
  }

  async function nextPoll() {
    await act(async () => {
      await vi.advanceTimersByTimeAsync(COLLECT_INTERVAL_MS)
    })
  }

  it('shows the number, waits, then signs in once a trusted device approves', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    createDeviceSignInRequest.mockResolvedValue({ secret: 's', matchNumber: 42, expiresAt: expiresSoon() })
    collectDeviceSignInRequest
      .mockResolvedValueOnce({ status: 'pending' })
      .mockResolvedValueOnce({ status: 'approved', kind: 'trusted', ...session })
    const onSuccess = renderLogin()
    await askFor('me@example.com')
    expect(createDeviceSignInRequest).toHaveBeenCalledWith('me@example.com')
    expect(screen.getByText('42')).toBeInTheDocument()
    await nextPoll()
    expect(adoptSession).not.toHaveBeenCalled()
    await nextPoll()
    await waitFor(() => expect(onSuccess).toHaveBeenCalled())
    expect(collectDeviceSignInRequest).toHaveBeenCalledWith('s')
    expect(adoptSession).toHaveBeenCalledWith(expect.objectContaining({ access_token: 'a' }))
    // Signed in: no more asking.
    const calls = collectDeviceSignInRequest.mock.calls.length
    await nextPoll()
    expect(collectDeviceSignInRequest.mock.calls.length).toBe(calls)
  })

  it('approved as restricted, the browser becomes a wall display', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    createDeviceSignInRequest.mockResolvedValue({ secret: 's', matchNumber: 17, expiresAt: expiresSoon() })
    collectDeviceSignInRequest.mockResolvedValue({
      status: 'approved',
      kind: 'restricted',
      deviceId: 'd1',
      name: 'Kitchen',
    })
    renderLogin()
    await askFor('me@example.com')
    await nextPoll()
    expect(await screen.findByText('wall')).toBeInTheDocument()
    expect(adoptSession).not.toHaveBeenCalled()
  })

  it('a declined or expired request gives nothing and says it is over', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    createDeviceSignInRequest.mockResolvedValue({ secret: 's', matchNumber: 42, expiresAt: expiresSoon() })
    collectDeviceSignInRequest.mockResolvedValue({ status: 'closed' })
    const onSuccess = renderLogin()
    await askFor('me@example.com')
    await nextPoll()
    expect(await screen.findByText(/this request is over/i)).toBeInTheDocument()
    expect(onSuccess).not.toHaveBeenCalled()
    expect(adoptSession).not.toHaveBeenCalled()
    expect(screen.getByRole('button', { name: /send a new request/i })).toBeInTheDocument()
  })
})
