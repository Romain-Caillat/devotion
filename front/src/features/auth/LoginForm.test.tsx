import { describe, it, expect, vi, beforeEach } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import axe from 'axe-core'

const loginMock = vi.fn()
const useAuthState = {
  user: null as null | { id: string; email: string },
  isAuthenticating: false,
  error: null as string | null,
  login: loginMock,
  logout: vi.fn(),
  isAuthenticated: false,
}
vi.mock('@/lib/auth', () => ({
  useAuth: () => useAuthState,
}))

import { LoginForm } from './LoginForm'
import { ApiError, tooManyAttemptsMessage } from '@/lib/api'

beforeEach(() => {
  loginMock.mockReset()
  useAuthState.user = null
  useAuthState.isAuthenticating = false
  useAuthState.error = null
  useAuthState.isAuthenticated = false
})

describe('LoginForm (Story 4.1)', () => {
  it('renders email + password + submit + error region with correct ARIA', () => {
    render(<LoginForm />)
    expect(screen.getByLabelText(/email/i)).toBeInTheDocument()
    expect(screen.getByLabelText(/password/i)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /log in/i })).toBeInTheDocument()
    expect(screen.getByRole('alert')).toBeInTheDocument()
  })

  it('submitting calls login with the form values', async () => {
    loginMock.mockResolvedValueOnce(undefined)
    render(<LoginForm />)
    fireEvent.change(screen.getByLabelText(/email/i), {
      target: { value: 'lina@example.com' },
    })
    fireEvent.change(screen.getByLabelText(/password/i), {
      target: { value: 'correctbatteryhorsestaple' },
    })
    fireEvent.click(screen.getByRole('button', { name: /log in/i }))
    await waitFor(() => {
      expect(loginMock).toHaveBeenCalledWith(
        'lina@example.com',
        'correctbatteryhorsestaple',
      )
    })
  })

  it('shows local error message on failed login', async () => {
    loginMock.mockRejectedValueOnce(new Error('boom'))
    render(<LoginForm />)
    fireEvent.change(screen.getByLabelText(/email/i), {
      target: { value: 'lina@example.com' },
    })
    fireEvent.change(screen.getByLabelText(/password/i), {
      target: { value: 'badpassword' },
    })
    fireEvent.click(screen.getByRole('button', { name: /log in/i }))
    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent(/invalid/i)
    })
  })

  it('access/rate-limit-sign-in — a refused attempt says when to retry', async () => {
    loginMock.mockRejectedValueOnce(
      new ApiError('Too many attempts. Try again later.', 'TOO_MANY_ATTEMPTS', undefined, 429, 120),
    )
    render(<LoginForm />)
    fireEvent.change(screen.getByLabelText(/email/i), {
      target: { value: 'lina@example.com' },
    })
    fireEvent.change(screen.getByLabelText(/password/i), {
      target: { value: 'badpassword' },
    })
    fireEvent.click(screen.getByRole('button', { name: /log in/i }))
    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent(
        'Too many failed attempts. For your security, try again in 2 minutes.',
      )
    })
  })

  it('access/rate-limit-sign-in — the wait reads in seconds or minutes', () => {
    const at = (s?: number) => tooManyAttemptsMessage(new ApiError('x', 'TOO_MANY_ATTEMPTS', undefined, 429, s))
    expect(at(30)).toMatch(/in 30 seconds\.$/)
    expect(at(61)).toMatch(/in 2 minutes\.$/)
    expect(at(60)).toMatch(/in 1 minute\.$/)
    expect(at(undefined)).toMatch(/in a few minutes\.$/)
    expect(tooManyAttemptsMessage(new ApiError('x', 'INVALID_CREDENTIALS', undefined, 401))).toBeNull()
    expect(tooManyAttemptsMessage(new Error('x'))).toBeNull()
  })

  it('moves focus to error region after a failed submit (a11y)', async () => {
    loginMock.mockRejectedValueOnce(new Error('boom'))
    render(<LoginForm />)
    fireEvent.change(screen.getByLabelText(/email/i), {
      target: { value: 'lina@example.com' },
    })
    fireEvent.change(screen.getByLabelText(/password/i), {
      target: { value: 'pw12345678' },
    })
    fireEvent.click(screen.getByRole('button', { name: /log in/i }))
    await waitFor(() => {
      expect(document.activeElement).toBe(screen.getByRole('alert'))
    })
  })

  it('disables the submit button while authenticating', () => {
    useAuthState.isAuthenticating = true
    render(<LoginForm />)
    expect(screen.getByRole('button', { name: /logging in/i })).toBeDisabled()
  })

  /// Review patch [P9] — Task 7.3 mandated an axe-core a11y run on
  /// the rendered form. The dev pass shipped manual ARIA assertions
  /// only; this gate adds the canonical accessibility scan so a
  /// future regression that drops ARIA labels / role / focus
  /// management is caught automatically.
  it('passes axe-core accessibility check', async () => {
    const { container } = render(<LoginForm />)
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})
