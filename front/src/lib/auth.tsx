import { unlockSession } from './crypto/session'
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react'
import {
  logoutRequest,
  beginSessionRestore,
  refreshAccessToken,
  refreshRequest,
  registerAuthBridge,
  restoreSessionUntilAnswered,
  type AuthUser,
  type LoginResponse,
} from './api'
import { resetReadableBlocks } from './readableBlocks'
import { setSaveQueueUser } from './saveQueue'
import { activateAccount, wipeAfterRefusedSession, wipeAfterSignOut } from './offline/vaultSession'
import { setOfflineSession } from './offline/readCache'
import { reloadTo } from './pageReload'
import { forgetLastAccount, readLastAccount, rememberLastAccount } from './lastAccount'
import { storeInstalledRefreshToken } from './tauri'
import { currentLanguage, setLanguage } from '@/i18n'
import { LANGUAGES, type Language } from '@/i18n/config'

/**
 * Where the session stands:
 * - `restoring`: the silent refresh on mount has not been answered yet;
 * - `signed-in`: the server confirmed the session;
 * - `offline` (platform/work-offline): the network was down at start,
 *   so the app opened the last account known on this device without
 *   the server's word. `user` is then a stand-in built from that
 *   record (no email, no token); the refresh keeps trying behind it and
 *   turns the state into `signed-in` or, on a 401, `signed-out`;
 * - `signed-out`: no session.
 */
export type AuthStatus = 'restoring' | 'signed-in' | 'offline' | 'signed-out'

interface AuthState {
  /** The current user, or null when not authenticated. While `offline`,
   *  the last account known on this device (see `AuthStatus`). */
  user: AuthUser | null
  status: AuthStatus
  /** Last error message from a refresh attempt; cleared on success. */
  error: string | null
}

interface AuthContextValue extends AuthState {
  /** True while the silent-refresh-on-mount is in flight. */
  isAuthenticating: boolean
  isAuthenticated: boolean
  /** access/sign-in-without-password — take over a session a sign-in
   *  path (a passkey, an approved device request, the setup or a
   *  recovery link) already opened on the server. */
  adoptSession: (res: LoginResponse) => void
  /** access/account-menu — end this device's session and land on the
   *  sign-in screen with a fresh page (nothing of this account stays in
   *  memory). `switchAccount`: the sign-in screen then asks for a
   *  passkey of this device right away. Rejects, still signed in, when
   *  the server could not end the session. */
  logout: (opts?: { switchAccount?: boolean }) => Promise<void>
}

const AuthContext = createContext<AuthContextValue | null>(null)

/** Resolves when `work` does, or after `ms` at the latest. */
function withinMs(work: Promise<unknown>, ms: number): Promise<void> {
  let timer: ReturnType<typeof setTimeout> | undefined
  return Promise.race([
    work.then(() => undefined),
    new Promise<void>((resolve) => {
      timer = setTimeout(resolve, ms)
    }),
  ]).finally(() => clearTimeout(timer))
}

/** platform/work-offline — the session was refused (401): what was read
 *  on this device goes, what waits to be sent stays (not proof of a
 *  revocation). The account is the one on screen, else the last one
 *  known here (a refused start). */
function wipeReadCacheOf(userId: string | null | undefined): void {
  const id = userId ?? readLastAccount()?.id
  if (id) void wipeAfterRefusedSession(id).catch(() => undefined)
}

const REDIRECT_EVENT = 'auth-redirect-to-login'
const SESSION_CHANNEL = 'devotion-auth-session'

/**
 * Story 4.1 — central auth state for the React tree.
 *
 * - `accessToken` lives in a ref (memory only — NEVER localStorage /
 *   sessionStorage / IndexedDB). The HttpOnly refresh cookie is the
 *   only persisted credential; XSS cannot read it. The 15-minute
 *   access TTL caps the blast radius of a brief in-memory leak.
 * - On mount, attempts a silent refresh: the cookie may still be
 *   valid from a previous session. If yes → user is restored without
 *   asking for credentials. If no → user stays null and `<RequireAuth>`
 *   sends them to /login.
 * - Registers an `AuthBridge` with `lib/api.ts` so the request wrapper
 *   can attach `Authorization: Bearer …` and trigger transparent
 *   refresh on 401 without importing this module (avoids a cycle).
 */
export function AuthProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<AuthState>({
    user: null,
    status: 'restoring',
    error: null,
  })
  const accessTokenRef = useRef<string | null>(null)
  // Hold API requests until the session restore below settles (see
  // `beginSessionRestore`). Opened during render, before any child
  // effect can fire a request.
  const [endSessionRestore] = useState(() => beginSessionRestore())

  const setSession = useCallback(
    (user: AuthUser | null, accessToken: string | null) => {
      accessTokenRef.current = accessToken
      if (user) rememberLastAccount(user)
      setOfflineSession(false)
      setState({ user, status: user ? 'signed-in' : 'signed-out', error: null })
    },
    [],
  )

  // Unsaved edits are kept per user; once signed in, replay whatever a
  // previous session on this browser could not deliver.
  // platform/work-offline — while the tab runs on the last known account
  // without the server, screens read the local vault only.
  useEffect(() => {
    setOfflineSession(state.status === 'offline')
  }, [state.status])

  const userId = state.user?.id ?? null
  useEffect(() => {
    // platform/work-offline — the account's vault opens, its local
    // queues load from it, then they replay (see vaultSession.ts).
    void activateAccount(userId)
    // What one account may read says nothing about the next one.
    resetReadableBlocks()
  }, [userId])

  // polish-errors-lang — the language chosen on the account wins once
  // signed in (and is kept on this device for the next sign-in screen).
  // Applied when the account arrives, not on each token refresh: a
  // choice just made here, still on its way to the server, stays.
  const accountLanguageRef = useRef<string | null | undefined>(null)
  accountLanguageRef.current = state.user?.language
  useEffect(() => {
    const lang = accountLanguageRef.current
    if (!userId || !lang || !(LANGUAGES as readonly string[]).includes(lang)) return
    if (lang !== currentLanguage()) void setLanguage(lang as Language)
  }, [userId])

  const adoptSession = useCallback(
    (res: LoginResponse) => {
      // platform/work-offline — the installed app keeps the refresh
      // token in the OS keychain (no-op in a browser: the cookie).
      void storeInstalledRefreshToken(res.refresh_token)
      setSession(res.user, res.access_token)
    },
    [setSession],
  )

  // access/account-menu — leave the account with a full page load (see
  // `reloadTo`), which resets everything else. The save queue is
  // emptied first: its copy is already stored under the account's id,
  // and a queue left in memory would make the browser ask "leave the
  // page?" on top of our own warning. The rest (session, live-body
  // scope) is left to the reload on purpose: an open live page stores
  // its last edits for this account as the page goes away.
  const leaveAccount = useCallback((to: string) => {
    // access/enforce-encryption-tiers — no key outlives the account.
    unlockSession.lockAll()
    setSaveQueueUser(null)
    accessTokenRef.current = null
    reloadTo(to)
  }, [])

  const channelRef = useRef<BroadcastChannel | null>(null)

  const logout = useCallback(
    async (opts: { switchAccount?: boolean } = {}) => {
      try {
        await logoutRequest()
      } catch (err) {
        // Only the server can clear the refresh cookie (HttpOnly). Left
        // in place, the next page load would sign this account back in:
        // stay, and let the caller say it failed. A 401 means the
        // session is over already.
        if ((err as { status?: number } | null)?.status !== 401) throw err
      }
      await storeInstalledRefreshToken(null)
      // platform/work-offline — an explicit sign-out leaves no account
      // for an offline start to reopen, and nothing that was read
      // (owner decision "déconnexion"): only what waits to be sent
      // stays, for this account's next sign-in here. Bounded: a stuck
      // storage must not hold the sign-out.
      const leaving = userIdRef.current
      await withinMs(
        Promise.all([leaving ? wipeAfterSignOut(leaving) : null, forgetLastAccount()]),
        2_000,
      ).catch((err: unknown) => console.warn('[offline] read cache not wiped at sign-out', err))
      // The other tabs share the cookie that was just cleared.
      channelRef.current?.postMessage({ type: 'signed-out' })
      leaveAccount(opts.switchAccount ? '/login?switch=1' : '/login')
    },
    [leaveAccount],
  )

  // Tabs of this browser share the refresh cookie, and each refresh
  // revokes the access token it replaces. A tab that refreshed tells the
  // others its new token, so they carry on with it instead of meeting a
  // 401 and rotating the cookie once more. A tab that signed out tells
  // the others too: they leave for the sign-in screen as well.
  const userIdRef = useRef<string | null>(null)
  userIdRef.current = state.user?.id ?? null
  useEffect(() => {
    if (typeof BroadcastChannel === 'undefined') return
    const channel = new BroadcastChannel(SESSION_CHANNEL)
    channel.onmessage = (event: MessageEvent) => {
      const msg = event.data as { type?: string; userId?: string; accessToken?: string } | null
      if (msg?.type === 'signed-out') {
        if (userIdRef.current) leaveAccount('/login')
        return
      }
      if (msg?.type !== 'refreshed' || !msg.accessToken) return
      // Only a tab signed in as the same account adopts it.
      if (userIdRef.current && msg.userId === userIdRef.current) {
        accessTokenRef.current = msg.accessToken
      }
    }
    channelRef.current = channel
    return () => {
      channelRef.current = null
      channel.close()
    }
  }, [leaveAccount])

  // platform/work-offline — a start without network opens the shell of
  // the last account signed in on this device (a 401 on its refresh
  // does not forget it: it may be an expiry, and later lots find the
  // account's offline data through it). Only while still restoring, and
  // only when there is such an account: otherwise keep waiting.
  const enterOffline = useCallback(() => {
    const last = readLastAccount()
    if (!last) return
    setState((s) => {
      if (s.status !== 'restoring') return s
      // Now, before the screens mount and read: from the vault only.
      setOfflineSession(true)
      return {
        user: { id: last.id, email: '', name: last.name, language: last.language },
        status: 'offline',
        error: null,
      }
    })
  }, [])

  const refresh = useCallback(async (): Promise<string | null> => {
    try {
      const res = await refreshRequest()
      // Another account signed in on this browser meanwhile (the cookie
      // is shared): start over as that account instead of showing its
      // session over what this tab holds of the previous one.
      if (userIdRef.current && res.user.id !== userIdRef.current) {
        leaveAccount('/')
        return null
      }
      setSession(res.user, res.access_token)
      channelRef.current?.postMessage({
        type: 'refreshed',
        userId: res.user.id,
        accessToken: res.access_token,
      })
      return res.access_token
    } catch (err) {
      // Only a refusal from the server ends the session. Anything else
      // (network error, 502/503/504 while the server restarts) keeps the
      // user signed in: rethrown, it makes the caller retry.
      const status = (err as { status?: number } | null)?.status
      if (status === 401) {
        accessTokenRef.current = null
        wipeReadCacheOf(userIdRef.current)
        setState({ user: null, status: 'signed-out', error: null })
        return null
      }
      // platform/work-offline — no answer at all (the network is down),
      // or a gateway saying the server behind it is unreachable: a start
      // still waiting opens the last known account meanwhile, and the
      // retry loop keeps asking behind it.
      if (status === undefined || status === 502 || status === 503 || status === 504) enterOffline()
      throw err
    }
  }, [setSession, leaveAccount, enterOffline])

  // The WebSocket connections (live editing, realtime) authenticate
  // with the access token at connect time and cannot refresh it on a
  // 401 like REST calls do. Renew it before its 15 minutes run out so a
  // reconnect always carries a valid one.
  const signedIn = state.user !== null
  useEffect(() => {
    if (!signedIn) return
    const timer = setInterval(() => void refreshAccessToken(), 10 * 60 * 1000)
    return () => clearInterval(timer)
  }, [signedIn])

  const onUnauthenticated = useCallback(() => {
    unlockSession.lockAll()
    accessTokenRef.current = null
    wipeReadCacheOf(userIdRef.current)
    setState({ user: null, status: 'signed-out', error: null })
    if (typeof window !== 'undefined') {
      window.dispatchEvent(new Event(REDIRECT_EVENT))
    }
  }, [])

  // Bridge registration — done eagerly + on every change. The bridge
  // captures stable refs so api.ts doesn't see stale closures.
  useEffect(() => {
    registerAuthBridge({
      getAccessToken: () => accessTokenRef.current,
      refresh,
      onUnauthenticated,
    })
    return () => {
      registerAuthBridge(null)
    }
  }, [refresh, onUnauthenticated])

  // Silent refresh on mount. Reads the HttpOnly cookie if present.
  //
  // Guarded to run exactly once: StrictMode's dev-only double-invoke of
  // mount effects would otherwise fire two concurrent refreshRequest()
  // calls. Refresh-token rotation is single-use, so the first call
  // rotates the cookie and the second (racing on the now-stale token)
  // comes back 401 — which then clobbers the successful session with
  // a logged-out state. The ref survives the fake unmount/remount pair
  // StrictMode performs on the same component instance, so only the
  // first invocation's request is ever sent.
  //
  // It goes through `refreshAccessToken`, the same single-flight refresh
  // the request wrapper uses on a 401: the sidebar and other views start
  // fetching before this resolves, get a 401 (no token yet) and join
  // this very refresh instead of racing a second one on the same,
  // already-rotated cookie (which would come back 401 and sign out).
  const initialRefreshStartedRef = useRef(false)
  useEffect(() => {
    if (initialRefreshStartedRef.current) return
    initialRefreshStartedRef.current = true
    // The browser already knows it has no network: no need to wait for
    // the first refresh attempt to fail.
    if (typeof navigator !== 'undefined' && navigator.onLine === false) enterOffline()
    void (async () => {
      try {
        await restoreSession()
      } finally {
        endSessionRestore()
      }
    })()
    async function restoreSession() {
      // `refresh` (via the bridge) sets the session itself on success.
      // While the server does not answer, keep the spinner (or, without
      // network, the offline shell) and the request gate closed and keep
      // trying: a restart is not a sign-out.
      const outcome = await restoreSessionUntilAnswered()
      if (outcome === 'ok') return
      // No valid session — leave user null, stop the spinner.
      setState({ user: null, status: 'signed-out', error: null })
    }
  }, [setSession, enterOffline])

  const value = useMemo<AuthContextValue>(
    () => ({
      ...state,
      isAuthenticating: state.status === 'restoring',
      isAuthenticated: state.user !== null,
      adoptSession,
      logout,
    }),
    [state, adoptSession, logout],
  )

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>
}

export function useAuth(): AuthContextValue {
  const ctx = useContext(AuthContext)
  if (!ctx) {
    throw new Error('useAuth must be used inside <AuthProvider>')
  }
  return ctx
}

/** The signed-in account, or null (signed out, or outside the provider:
 *  an editor mounted on its own in a test). */
export function useCurrentUser(): AuthUser | null {
  return useContext(AuthContext)?.user ?? null
}

export const AUTH_REDIRECT_EVENT = REDIRECT_EVENT
