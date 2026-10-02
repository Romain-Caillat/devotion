import { appSignInExchange, type LoginResponse } from './api'
import { isInstalledApp } from './crypto/session'
import { serverOrigin } from './serverOrigin'
import { tauriInvoke } from './tauri'

/**
 * access/sign-in-from-app — the installed iPhone app cannot use a
 * passkey in its own page: the page is not on the server's domain, so
 * the system refuses the passkeys bound to it. The app opens the system
 * sign-in sheet on the server's `/app-sign-in` page instead; the person
 * signs in there with their passkey, and the page sends the app back a
 * one-time code. The code is bound to the SHA-256 of a secret that never
 * leaves the app (PKCE): the app trades both for its session.
 */

export const APP_SIGN_IN_PATH = '/app-sign-in'
const CALLBACK_SCHEME = 'devotion'
const CALLBACK_HOST = 'app-sign-in'

const CHALLENGE = /^[A-Za-z0-9_-]{43}$/
const STATE = /^[A-Za-z0-9_-]{22,64}$/
const CODE = /^[A-Za-z0-9_-]{20,128}$/

function base64url(bytes: Uint8Array): string {
  let s = ''
  for (const b of bytes) s += String.fromCharCode(b)
  return btoa(s).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')
}

/** 32 random bytes, base64url: the app's secret, or the sheet's state. */
export function randomSecret(): string {
  const bytes = new Uint8Array(32)
  crypto.getRandomValues(bytes)
  return base64url(bytes)
}

/** The challenge the server keeps: base64url(SHA-256(secret)). */
export async function challengeOf(verifier: string): Promise<string> {
  const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(verifier))
  return base64url(new Uint8Array(digest))
}

export function isChallenge(s: string): boolean {
  return CHALLENGE.test(s)
}

export function isState(s: string): boolean {
  return STATE.test(s)
}

/** The server page the sheet opens. */
export function appSignInUrl(origin: string, challenge: string, state: string): string {
  const url = new URL(APP_SIGN_IN_PATH, origin)
  url.searchParams.set('challenge', challenge)
  url.searchParams.set('state', state)
  return url.toString()
}

/** Where the page sends the app back. Built here, never taken from the
 *  page's address: the page cannot be made to send a code elsewhere. */
export function callbackUrl(code: string, state: string): string {
  return `${CALLBACK_SCHEME}://${CALLBACK_HOST}?code=${encodeURIComponent(code)}&state=${encodeURIComponent(state)}`
}

/** The code in the sheet's return address; null unless it is ours and
 *  answers this very sheet (same state). */
export function codeFromCallback(returned: string, state: string): string | null {
  let url: URL
  try {
    url = new URL(returned)
  } catch {
    return null
  }
  if (url.protocol !== `${CALLBACK_SCHEME}:` || url.host !== CALLBACK_HOST) return null
  if (url.searchParams.get('state') !== state) return null
  const code = url.searchParams.get('code') ?? ''
  return CODE.test(code) ? code : null
}

/** The iPhone and iPad app signs in through the system sheet. */
export function systemSheetSignInAvailable(): boolean {
  if (!isInstalledApp() || typeof navigator === 'undefined') return false
  const ua = navigator.userAgent
  return /iPhone|iPad|iPod/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1)
}

/** The person closed the sheet. */
export class SheetCancelled extends Error {
  constructor() {
    super('cancelled')
    this.name = 'SheetCancelled'
  }
}

/** The sheet came back without a code of ours. */
export class SheetReturnRefused extends Error {
  constructor() {
    super('unexpected return address')
    this.name = 'SheetReturnRefused'
  }
}

/** Sign in through the system sheet: the passkey on the server's own
 *  page, then the code and the secret for this app's session. */
export async function signInThroughSystemSheet(): Promise<LoginResponse> {
  const invoke = tauriInvoke()
  if (!invoke) throw new Error('not in the installed app')
  const verifier = randomSecret()
  const state = randomSecret()
  const challenge = await challengeOf(verifier)
  let returned: { url: string }
  try {
    returned = await invoke<{ url: string }>('plugin:web-auth|authenticate', {
      url: appSignInUrl(serverOrigin(), challenge, state),
      callbackScheme: CALLBACK_SCHEME,
    })
  } catch (err) {
    if ((err as { code?: string } | null)?.code === 'CANCELLED') throw new SheetCancelled()
    throw err
  }
  const code = codeFromCallback(returned.url, state)
  if (!code) throw new SheetReturnRefused()
  return appSignInExchange(code, verifier)
}
