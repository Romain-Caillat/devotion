/**
 * platform/work-offline — where the Devotion server is.
 *
 * The web build is served by the server itself: every address stays
 * relative (`/api/...`) and this module changes nothing. The installed
 * app (Tauri) loads its bundled pages from `tauri://localhost` (or
 * `http://tauri.localhost`), so it must be told the server's origin
 * once, on a first-run screen; it is kept on the device and used for
 * REST, GraphQL, both WebSockets, file addresses and shared links.
 *
 * Read synchronously: the GraphQL client and the probes are built at
 * module load, before any await. Changing the origin reloads the app.
 */

import { isInstalledApp } from './crypto/session'

export const SERVER_ORIGIN_KEY = 'devotion:server-origin'

let cached: string | null | undefined

function readStored(): string | null {
  try {
    const raw = localStorage.getItem(SERVER_ORIGIN_KEY)
    return raw ? normalizeServerOrigin(raw) : null
  } catch {
    return null
  }
}

/** The configured origin of the installed app, or null (not set yet,
 *  or the web build, which always talks to its own origin). */
export function configuredServerOrigin(): string | null {
  if (!isInstalledApp()) return null
  if (cached === undefined) cached = readStored()
  return cached
}

/** True when the installed app still needs its server's address. */
export function needsServerOrigin(): boolean {
  return isInstalledApp() && configuredServerOrigin() === null
}

/** `''` on the web (relative addresses), the server's origin in the app. */
export function serverOrigin(): string {
  return configuredServerOrigin() ?? ''
}

/** Address of a REST/GraphQL route: `apiUrl('/health')` → `/api/health`
 *  on the web, `https://home.example/api/health` in the installed app. */
export function apiUrl(path: string): string {
  return `${serverOrigin()}/api${path}`
}

/**
 * Cookies to send. The installed app talks to another site: the
 * server's cookies are `SameSite=Strict` and never travel there, and
 * asking for them would make every answer unreadable (the server does
 * not allow credentials cross-origin). It sends none and relies on the
 * access token plus the refresh token kept in the OS keychain.
 */
export function requestCredentials(): RequestCredentials {
  return isInstalledApp() ? 'omit' : 'include'
}

/** `ws(s)://host` of the server, for the two WebSocket routes. */
export function wsOrigin(): string {
  const origin = configuredServerOrigin()
  if (origin) return origin.replace(/^http/, 'ws')
  if (typeof window === 'undefined') return 'ws://localhost:3334'
  const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:'
  return `${protocol}//${window.location.host}`
}

/** The origin people open in a browser, for links meant to be shared
 *  (a page link, the calendar address): the server's in the app. */
export function publicOrigin(): string {
  return configuredServerOrigin() ?? window.location.origin
}

/** Make a server-relative address (`/api/files/...`) absolute in the
 *  installed app; anything else passes through. */
export function resolveServerUrl(url: string): string {
  const origin = configuredServerOrigin()
  return origin && url.startsWith('/') && !url.startsWith('//') ? `${origin}${url}` : url
}

const LOCAL_HOSTS = new Set(['localhost', '127.0.0.1', '[::1]'])

/**
 * `https://home.example.org/` → `https://home.example.org`; null when
 * it is not an address the app can use. Plain `http` is accepted for
 * this machine only (development): the app's pages are a secure
 * context and the system refuses clear-text addresses elsewhere.
 */
export function normalizeServerOrigin(input: string): string | null {
  let text = input.trim()
  if (!text) return null
  if (!/^[a-z][a-z0-9+.-]*:\/\//i.test(text)) text = `https://${text}`
  let url: URL
  try {
    url = new URL(text)
  } catch {
    return null
  }
  if (url.username || url.password) return null
  if (url.protocol === 'http:' && !LOCAL_HOSTS.has(url.hostname)) return null
  if (url.protocol !== 'https:' && url.protocol !== 'http:') return null
  return url.origin
}

/** Why an address was refused, for the first-run screen. */
export type ServerCheck = { ok: true; origin: string } | { ok: false; reason: 'invalid' | 'unreachable' | 'notDevotion' }

/** Ask `<origin>/api/health` whether a Devotion server answers there. */
export async function checkServerOrigin(input: string, fetcher: typeof fetch = fetch): Promise<ServerCheck> {
  const origin = normalizeServerOrigin(input)
  if (!origin) return { ok: false, reason: 'invalid' }
  let res: Response
  try {
    res = await fetcher(`${origin}/api/health`, {
      credentials: 'omit',
      cache: 'no-store',
      signal: typeof AbortSignal !== 'undefined' && 'timeout' in AbortSignal ? AbortSignal.timeout(10_000) : undefined,
    })
  } catch {
    return { ok: false, reason: 'unreachable' }
  }
  if (!res.ok) return { ok: false, reason: 'notDevotion' }
  try {
    const body = (await res.json()) as { status?: unknown; data?: { status?: unknown } } | null
    const status = body?.status ?? body?.data?.status
    if (status !== 'ok') return { ok: false, reason: 'notDevotion' }
  } catch {
    return { ok: false, reason: 'notDevotion' }
  }
  return { ok: true, origin }
}

/** Keep `origin` on this device (the caller reloads the app). */
export function saveServerOrigin(origin: string): void {
  localStorage.setItem(SERVER_ORIGIN_KEY, origin)
  cached = origin
}

/** Forget the server (the first-run screen shows again). */
export function forgetServerOrigin(): void {
  try {
    localStorage.removeItem(SERVER_ORIGIN_KEY)
  } catch {
    // Storage blocked: nothing was kept.
  }
  cached = null
}

/** Test-only. */
export function resetServerOriginForTests(): void {
  cached = undefined
}
