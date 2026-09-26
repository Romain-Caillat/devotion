import { describe, it, expect, vi, beforeEach } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'

const loginMock = vi.fn()
vi.mock('@/lib/auth', () => ({
  useAuth: () => ({
    user: null,
    isAuthenticating: false,
    isAuthenticated: false,
    error: null,
    login: loginMock,
    logout: vi.fn(),
  }),
}))

const getSetupStatus = vi.fn()
const completeSetupRequest = vi.fn()
vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return {
    ApiError: actual.ApiError,
    tooManyAttemptsMessage: actual.tooManyAttemptsMessage,
    getSetupStatus: (...a: unknown[]) => getSetupStatus(...a),
    completeSetupRequest: (...a: unknown[]) => completeSetupRequest(...a),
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
  loginMock.mockReset()
  getSetupStatus.mockReset()
  completeSetupRequest.mockReset()
  getSetupStatus.mockResolvedValue({ needs_setup: true })
})

describe('SetupRoute (platform/deploy-self-hosted)', () => {
  it('prefills the code from the link, creates the owner and signs in', async () => {
    completeSetupRequest.mockResolvedValue({ user: { id: 'u', email: 'me@example.com' } })
    loginMock.mockResolvedValue(undefined)
    renderAt('/setup?token=abc123')
    expect(screen.getByLabelText(/setup code/i)).toHaveValue('abc123')
    fill(/^email/i, 'me@example.com')
    fill(/^password/i, 'long enough pw')
    fill(/confirm password/i, 'long enough pw')
    fireEvent.click(screen.getByRole('button', { name: /create the owner account/i }))
    await waitFor(() => expect(screen.getByText('home')).toBeInTheDocument())
    expect(completeSetupRequest).toHaveBeenCalledWith('abc123', 'me@example.com', 'long enough pw')
    expect(loginMock).toHaveBeenCalledWith('me@example.com', 'long enough pw')
  })

  it('refuses mismatched passwords without calling the server', async () => {
    renderAt('/setup?token=abc123')
    fill(/^email/i, 'me@example.com')
    fill(/^password/i, 'long enough pw')
    fill(/confirm password/i, 'something else')
    fireEvent.click(screen.getByRole('button', { name: /create the owner account/i }))
    expect(await screen.findByRole('alert')).toHaveTextContent(/do not match/i)
    expect(completeSetupRequest).not.toHaveBeenCalled()
  })

  it('explains a wrong setup code', async () => {
    completeSetupRequest.mockRejectedValue(
      new ApiError('Insufficient role.', 'INVALID_SETUP_TOKEN', undefined, 403),
    )
    renderAt('/setup')
    fill(/setup code/i, 'wrong')
    fill(/^email/i, 'me@example.com')
    fill(/^password/i, 'long enough pw')
    fill(/confirm password/i, 'long enough pw')
    fireEvent.click(screen.getByRole('button', { name: /create the owner account/i }))
    await waitFor(() =>
      expect(screen.getByRole('alert')).toHaveTextContent(/setup code is not valid/i),
    )
    expect(loginMock).not.toHaveBeenCalled()
  })

  it('access/rate-limit-sign-in — too many wrong codes says when to retry', async () => {
    completeSetupRequest.mockRejectedValue(
      new ApiError('Too many attempts. Try again later.', 'TOO_MANY_ATTEMPTS', undefined, 429, 30),
    )
    renderAt('/setup')
    fill(/setup code/i, 'wrong')
    fill(/^email/i, 'me@example.com')
    fill(/^password/i, 'long enough pw')
    fill(/confirm password/i, 'long enough pw')
    fireEvent.click(screen.getByRole('button', { name: /create the owner account/i }))
    await waitFor(() =>
      expect(screen.getByRole('alert')).toHaveTextContent(/try again in 30 seconds/i),
    )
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
