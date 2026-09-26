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
    login: vi.fn(),
    adoptSession,
    logout: vi.fn(),
  }),
}))

const getSetupStatus = vi.fn()
const beginSetupRequest = vi.fn()
const finishSetupRequest = vi.fn()
vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return {
    ApiError: actual.ApiError,
    tooManyAttemptsMessage: actual.tooManyAttemptsMessage,
    getSetupStatus: (...a: unknown[]) => getSetupStatus(...a),
    beginSetupRequest: (...a: unknown[]) => beginSetupRequest(...a),
    finishSetupRequest: (...a: unknown[]) => finishSetupRequest(...a),
  }
})

const createPasskey = vi.fn()
let supported = true
vi.mock('@/lib/webauthn', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/webauthn')>()
  return {
    ...actual,
    passkeysSupported: () => supported,
    createPasskey: (...a: unknown[]) => createPasskey(...a),
  }
})

import { ApiError } from '@/lib/api'
import { SetupRoute } from './SetupRoute'
import { LoginRoute } from './LoginRoute'

function renderAt(path: string) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route path="/setup" element={<SetupRoute />} />
        <Route path="/login" element={<LoginRoute />} />
        <Route path="/" element={<p>home</p>} />
      </Routes>
    </MemoryRouter>,
  )
}

function fill(label: RegExp, value: string) {
  fireEvent.change(screen.getByLabelText(label), { target: { value } })
}

beforeEach(() => {
  adoptSession.mockReset()
  getSetupStatus.mockReset()
  beginSetupRequest.mockReset()
  finishSetupRequest.mockReset()
  createPasskey.mockReset()
  supported = true
  getSetupStatus.mockResolvedValue({ needs_setup: true, passkeys: true })
})

const session = {
  user: { id: 'u', email: 'me@example.com' },
  access_token: 'a',
  refresh_token: 'r',
  access_expires_at: '2026-01-01T00:00:00Z',
}

function submit() {
  fireEvent.click(screen.getByRole('button', { name: /create the owner account/i }))
}

describe('SetupRoute (platform/deploy-self-hosted, access/sign-in-without-password)', () => {
  it('prefills the code, creates the owner with a passkey and lands signed in', async () => {
    beginSetupRequest.mockResolvedValue({ ceremonyId: 'c1', options: { publicKey: {} } })
    createPasskey.mockResolvedValue({ id: 'cred' })
    finishSetupRequest.mockResolvedValue(session)
    renderAt('/setup?token=abc123')
    expect(screen.getByLabelText(/setup code/i)).toHaveValue('abc123')
    expect(screen.queryByLabelText(/password/i)).not.toBeInTheDocument()
    fill(/^email/i, 'me@example.com')
    submit()
    await waitFor(() => expect(screen.getByText('home')).toBeInTheDocument())
    expect(beginSetupRequest).toHaveBeenCalledWith('abc123', 'me@example.com')
    expect(finishSetupRequest).toHaveBeenCalledWith('c1', { id: 'cred' })
    expect(adoptSession).toHaveBeenCalledWith(session)
  })

  it('a closed passkey prompt creates nothing and says how to retry', async () => {
    beginSetupRequest.mockResolvedValue({ ceremonyId: 'c1', options: { publicKey: {} } })
    createPasskey.mockRejectedValue(Object.assign(new Error('x'), { name: 'NotAllowedError' }))
    renderAt('/setup?token=abc123')
    fill(/^email/i, 'me@example.com')
    submit()
    await waitFor(() =>
      expect(screen.getByRole('alert')).toHaveTextContent(/no passkey was created/i),
    )
    expect(finishSetupRequest).not.toHaveBeenCalled()
    expect(adoptSession).not.toHaveBeenCalled()
  })

  it('explains a wrong setup code', async () => {
    beginSetupRequest.mockRejectedValue(
      new ApiError('Insufficient role.', 'INVALID_SETUP_TOKEN', undefined, 403),
    )
    renderAt('/setup')
    fill(/setup code/i, 'wrong')
    fill(/^email/i, 'me@example.com')
    submit()
    await waitFor(() =>
      expect(screen.getByRole('alert')).toHaveTextContent(/setup code is not valid/i),
    )
    expect(createPasskey).not.toHaveBeenCalled()
  })

  it('access/rate-limit-sign-in — too many wrong codes says when to retry', async () => {
    beginSetupRequest.mockRejectedValue(
      new ApiError('Too many attempts. Try again later.', 'TOO_MANY_ATTEMPTS', undefined, 429, 30),
    )
    renderAt('/setup')
    fill(/setup code/i, 'wrong')
    fill(/^email/i, 'me@example.com')
    submit()
    await waitFor(() =>
      expect(screen.getByRole('alert')).toHaveTextContent(/try again in 30 seconds/i),
    )
  })

  it('a server without passkeys says so instead of failing later', async () => {
    getSetupStatus.mockResolvedValue({ needs_setup: true, passkeys: false })
    renderAt('/setup?token=abc123')
    await waitFor(() =>
      expect(screen.getByRole('alert')).toHaveTextContent(/cannot use passkeys/i),
    )
    expect(screen.getByRole('button', { name: /create the owner account/i })).toBeDisabled()
  })

  it('a browser without passkeys (plain http address) is told why', async () => {
    supported = false
    renderAt('/setup?token=abc123')
    expect(screen.getByRole('alert')).toHaveTextContent(/https:\/\//i)
    expect(screen.getByRole('button', { name: /create the owner account/i })).toBeDisabled()
  })

  it('sends an already set-up server to the login screen', async () => {
    getSetupStatus.mockResolvedValue({ needs_setup: false })
    renderAt('/setup')
    expect(await screen.findByRole('button', { name: /^log in$/i })).toBeInTheDocument()
  })

  it('the login screen of a fresh install leads to setup', async () => {
    renderAt('/login')
    expect(await screen.findByRole('heading', { name: /set up devotion/i })).toBeInTheDocument()
  })
})
