import { afterEach, describe, expect, it, vi } from 'vitest'

const appSignInExchange = vi.fn()
vi.mock('./api', () => ({ appSignInExchange: (...a: unknown[]) => appSignInExchange(...a) }))
vi.mock('./serverOrigin', () => ({ serverOrigin: () => 'https://home.example' }))

import {
  SheetCancelled,
  SheetReturnRefused,
  appSignInUrl,
  callbackUrl,
  challengeOf,
  codeFromCallback,
  isChallenge,
  isState,
  signInThroughSystemSheet,
} from './appSignIn'

type Internals = { invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown> }

function inApp(invoke: Internals['invoke']) {
  ;(window as unknown as { __TAURI_INTERNALS__?: Internals }).__TAURI_INTERNALS__ = { invoke }
}

afterEach(() => {
  delete (window as unknown as { __TAURI_INTERNALS__?: Internals }).__TAURI_INTERNALS__
  appSignInExchange.mockReset()
})

describe('access/sign-in-from-app — the sheet sign-in', () => {
  it('derives the S256 challenge of RFC 7636', async () => {
    const challenge = await challengeOf('dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk')
    expect(challenge).toBe('E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM')
    expect(isChallenge(challenge)).toBe(true)
    expect(isChallenge('short')).toBe(false)
    expect(isState('x'.repeat(21))).toBe(false)
  })

  it("opens the server's page and keeps only a return address of its own", () => {
    const url = new URL(appSignInUrl('https://home.example', 'c'.repeat(43), 's'.repeat(43)))
    expect(url.origin + url.pathname).toBe('https://home.example/app-sign-in')
    expect(url.searchParams.get('challenge')).toBe('c'.repeat(43))

    const state = 's'.repeat(43)
    const code = 'k'.repeat(43)
    expect(codeFromCallback(callbackUrl(code, state), state)).toBe(code)
    expect(codeFromCallback(callbackUrl(code, state), 't'.repeat(43))).toBeNull()
    expect(codeFromCallback(`devotion://open?code=${code}&state=${state}`, state)).toBeNull()
    expect(codeFromCallback(`evil://app-sign-in?code=${code}&state=${state}`, state)).toBeNull()
    expect(codeFromCallback(`devotion://app-sign-in?code=a%20b&state=${state}`, state)).toBeNull()
    expect(codeFromCallback('not a url', state)).toBeNull()
  })

  it("trades the sheet's code with the secret behind the challenge it sent", async () => {
    const invoke = vi.fn(async (_cmd: string, args?: Record<string, unknown>) => {
      const opened = new URL(String(args?.url))
      return { url: callbackUrl('k'.repeat(43), opened.searchParams.get('state') ?? '') }
    })
    inApp(invoke)
    appSignInExchange.mockResolvedValue({ access_token: 'a' })

    await expect(signInThroughSystemSheet()).resolves.toEqual({ access_token: 'a' })
    expect(invoke).toHaveBeenCalledWith('plugin:web-auth|authenticate', {
      url: expect.stringMatching(/^https:\/\/home\.example\/app-sign-in\?challenge=/),
      callbackScheme: 'devotion',
    })
    const sent = new URL(String(invoke.mock.calls[0][1]?.url)).searchParams.get('challenge')
    const [code, verifier] = appSignInExchange.mock.calls[0] as [string, string]
    expect(code).toBe('k'.repeat(43))
    expect(await challengeOf(verifier)).toBe(sent)
  })

  it('says when the sheet was closed, and refuses a foreign return', async () => {
    inApp(vi.fn().mockRejectedValue({ message: 'cancelled', code: 'CANCELLED' }))
    await expect(signInThroughSystemSheet()).rejects.toBeInstanceOf(SheetCancelled)

    inApp(vi.fn().mockResolvedValue({ url: callbackUrl('k'.repeat(43), 'other-state-other-state') }))
    await expect(signInThroughSystemSheet()).rejects.toBeInstanceOf(SheetReturnRefused)
    expect(appSignInExchange).not.toHaveBeenCalled()
  })
})
