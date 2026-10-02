import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router'

const passkeySignInOptions = vi.fn()
const appSignInRequest = vi.fn()
vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return {
    tooManyAttemptsMessage: actual.tooManyAttemptsMessage,
    passkeySignInOptions: (...a: unknown[]) => passkeySignInOptions(...a),
    appSignInRequest: (...a: unknown[]) => appSignInRequest(...a),
  }
})
const getPasskey = vi.fn()
vi.mock('@/lib/webauthn', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/webauthn')>()
  return { ...actual, passkeysSupported: () => true, getPasskey: (...a: unknown[]) => getPasskey(...a) }
})

import { AppSignInRoute } from './AppSignInRoute'

const CHALLENGE = 'E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM'
const STATE = 's'.repeat(43)

function at(search: string) {
  return render(
    <MemoryRouter initialEntries={[`/app-sign-in${search}`]}>
      <AppSignInRoute />
    </MemoryRouter>,
  )
}

const assign = vi.fn()
beforeEach(() => {
  vi.stubGlobal('location', { ...window.location, assign })
})
afterEach(() => {
  vi.unstubAllGlobals()
  assign.mockReset()
  passkeySignInOptions.mockReset()
  appSignInRequest.mockReset()
  getPasskey.mockReset()
})

describe('AppSignInRoute (access/sign-in-from-app)', () => {
  it('refuses an incomplete link', () => {
    at(`?challenge=short&state=${STATE}`)
    expect(screen.getByRole('alert')).toHaveTextContent(/incomplete/i)
    expect(screen.getByRole('button', { name: /use a passkey/i })).toBeDisabled()
  })

  it('signs in with the passkey and sends the app its code, never a session', async () => {
    passkeySignInOptions.mockResolvedValue({ ceremonyId: 'c1', options: { publicKey: {} } })
    getPasskey.mockResolvedValue({ id: 'cred' })
    appSignInRequest.mockResolvedValue({ code: 'k'.repeat(43) })
    at(`?challenge=${CHALLENGE}&state=${STATE}`)

    fireEvent.click(screen.getByRole('button', { name: /use a passkey/i }))
    await waitFor(() => expect(assign).toHaveBeenCalled())
    expect(appSignInRequest).toHaveBeenCalledWith('c1', { id: 'cred' }, CHALLENGE)
    expect(assign).toHaveBeenCalledWith(`devotion://app-sign-in?code=${'k'.repeat(43)}&state=${STATE}`)
    expect(screen.getByRole('status')).toHaveTextContent(/back to the app/i)
  })

  it('says when the passkey was refused, and stays on the page', async () => {
    passkeySignInOptions.mockResolvedValue({ ceremonyId: 'c1', options: { publicKey: {} } })
    getPasskey.mockResolvedValue({ id: 'cred' })
    appSignInRequest.mockRejectedValue(new Error('401'))
    at(`?challenge=${CHALLENGE}&state=${STATE}`)

    fireEvent.click(screen.getByRole('button', { name: /use a passkey/i }))
    expect(await screen.findByText(/was not accepted/i)).toBeInTheDocument()
    expect(assign).not.toHaveBeenCalled()
  })
})
