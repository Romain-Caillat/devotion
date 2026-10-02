import { beforeEach, describe, it, expect, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'

const { adoptSession, signInThroughSystemSheet, passkeySignInOptions } = vi.hoisted(() => ({
  adoptSession: vi.fn(),
  signInThroughSystemSheet: vi.fn(),
  passkeySignInOptions: vi.fn(),
}))

vi.mock('@/lib/auth', () => ({ useAuth: () => ({ adoptSession }) }))
vi.mock('@/lib/appSignIn', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/appSignIn')>()
  return {
    ...actual,
    systemSheetSignInAvailable: () => true,
    signInThroughSystemSheet: (...a: unknown[]) => signInThroughSystemSheet(...a),
  }
})
vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return {
    ApiError: actual.ApiError,
    tooManyAttemptsMessage: actual.tooManyAttemptsMessage,
    passkeySignInOptions: (...a: unknown[]) => passkeySignInOptions(...a),
    passkeySignInRequest: vi.fn(),
  }
})
// The app's own page cannot use passkeys: the sheet is the way.
vi.mock('@/lib/webauthn', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/webauthn')>()
  return { ...actual, passkeysSupported: () => false }
})

import { LoginForm } from './LoginForm'
import { SheetCancelled } from '@/lib/appSignIn'

beforeEach(() => {
  vi.clearAllMocks()
})

describe('LoginForm in the iPhone app (access/sign-in-from-app)', () => {
  it('signs in through the system sheet, never the page itself', async () => {
    const session = { access_token: 'a', refresh_token: 'r' }
    signInThroughSystemSheet.mockResolvedValueOnce(session)
    const onSuccess = vi.fn()
    render(<LoginForm onSuccess={onSuccess} />)

    fireEvent.click(screen.getByRole('button', { name: /use a passkey/i }))
    await waitFor(() => expect(adoptSession).toHaveBeenCalledWith(session))
    expect(onSuccess).toHaveBeenCalled()
    expect(passkeySignInOptions).not.toHaveBeenCalled()
  })

  it('a closed sheet says nothing was used', async () => {
    signInThroughSystemSheet.mockRejectedValueOnce(new SheetCancelled())
    render(<LoginForm />)
    fireEvent.click(screen.getByRole('button', { name: /use a passkey/i }))
    expect(await screen.findByText(/no passkey was used/i)).toBeInTheDocument()
  })

  it('does not open the sheet by itself (switch account)', () => {
    render(<LoginForm autoStart />)
    expect(signInThroughSystemSheet).not.toHaveBeenCalled()
  })
})
