import { describe, it, expect, vi, beforeEach } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import axe from 'axe-core'

vi.mock('@/lib/auth', () => ({
  useAuth: () => ({
    user: null,
    isAuthenticating: false,
    isAuthenticated: false,
    error: null,
    adoptSession: vi.fn(),
    logout: vi.fn(),
  }),
}))

const passkeySignInOptions = vi.fn()
vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return {
    ApiError: actual.ApiError,
    tooManyAttemptsMessage: actual.tooManyAttemptsMessage,
    passkeySignInOptions: (...a: unknown[]) => passkeySignInOptions(...a),
    passkeySignInRequest: vi.fn(),
  }
})

let browserPasskeys = true
vi.mock('@/lib/webauthn', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/webauthn')>()
  return { ...actual, passkeysSupported: () => browserPasskeys, getPasskey: vi.fn() }
})

import { LoginForm } from './LoginForm'
import { ApiError, tooManyAttemptsMessage } from '@/lib/api'

beforeEach(() => {
  passkeySignInOptions.mockReset()
  browserPasskeys = true
})

describe('LoginForm (access/sign-in-without-password)', () => {
  it('offers a passkey and a trusted device, never a password', () => {
    render(<LoginForm />)
    expect(screen.getByRole('button', { name: /use a passkey/i })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /ask a trusted device/i })).toBeInTheDocument()
    expect(document.querySelector('input[type="password"]')).toBeNull()
  })

  it('without passkeys on the server, asking a trusted device is the way in', () => {
    render(<LoginForm passkeysAvailable={false} />)
    expect(screen.queryByRole('button', { name: /use a passkey/i })).toBeNull()
    expect(screen.getByText(/this server cannot use passkeys yet/i)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /ask a trusted device/i })).toBeEnabled()
  })

  it('access/rate-limit-sign-in — a refused attempt says when to retry', async () => {
    passkeySignInOptions.mockRejectedValueOnce(
      new ApiError('Too many attempts. Try again later.', 'TOO_MANY_ATTEMPTS', undefined, 429, 120),
    )
    render(<LoginForm />)
    fireEvent.click(screen.getByRole('button', { name: /use a passkey/i }))
    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent(
        'Too many failed attempts. For your security, try again in 2 minutes.',
      )
      // a11y — focus lands on the message, in an effect after it shows.
      expect(document.activeElement).toBe(screen.getByRole('alert'))
    })
  })

  it('access/rate-limit-sign-in — the wait reads in seconds or minutes', () => {
    const at = (s?: number) => tooManyAttemptsMessage(new ApiError('x', 'TOO_MANY_ATTEMPTS', undefined, 429, s))
    expect(at(30)).toMatch(/in 30 seconds\.$/)
    expect(at(61)).toMatch(/in 2 minutes\.$/)
    expect(at(60)).toMatch(/in 1 minute\.$/)
    expect(at(undefined)).toMatch(/in a few minutes\.$/)
    expect(tooManyAttemptsMessage(new ApiError('x', 'INVALID_PASSKEY', undefined, 401))).toBeNull()
    expect(tooManyAttemptsMessage(new Error('x'))).toBeNull()
  })

  it('passes axe-core accessibility check', async () => {
    const { container } = render(<LoginForm />)
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})
