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
  loginRequest,
  logoutRequest,
  beginSessionRestore,
  refreshAccessToken,
  refreshRequest,
  registerAuthBridge,
  type AuthUser,
  type LoginResponse,
} from './api'
import { resetReadableBlocks } from './readableBlocks'
import { setSaveQueueUser } from './saveQueue'

interface AuthState {
  /** The current user, or null when not authenticated. */
  user: AuthUser | null
  /** True while the silent-refresh-on-mount or a login is in flight. */
  isAuthenticating: boolean
  /** Last error message from a login / refresh attempt; cleared on success. */
  error: string | null
}

interface AuthContextValue extends AuthState {
  isAuthenticated: boolean
  login: (email: string, password: string) => Promise<void>
  /** access/sign-in-without-password — take over a session another
   *  sign-in path (a passkey) already opened on the server. */
  adoptSession: (res: LoginResponse) => void
  logout: () => Promise<void>
}

const AuthContext = createContext<AuthContextValue | null>(null)

const REDIRECT_EVENT = 'auth-redirect-to-login'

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
    isAuthenticating: true,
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
      setState({ user, isAuthenticating: false, error: null })
    },
    [],
  )

  // Unsaved edits are kept per user; once signed in, replay whatever a
  // previous session on this browser could not deliver.
  const userId = state.user?.id ?? null
  useEffect(() => {
    setSaveQueueUser(userId)
    // What one account may read says nothing about the next one.
    resetReadableBlocks()
  }, [userId])

  const login = useCallback(
    async (email: string, password: string) => {
      setState((s) => ({ ...s, isAuthenticating: true, error: null }))
      try {
        const res = await loginRequest(email, password)
        setSession(res.user, res.access_token)
      } catch (err) {
        accessTokenRef.current = null
        setState({
          user: null,
          isAuthenticating: false,
          error: err instanceof Error ? err.message : 'Login failed',
        })
        throw err
      }
    },
    [setSession],
  )

  const adoptSession = useCallback(
    (res: LoginResponse) => setSession(res.user, res.access_token),
    [setSession],
  )

  const logout = useCallback(async () => {
    try {
      await logoutRequest()
    } catch {
      // Even if the network logout fails, drop local state — the user
      // intent is "I want out".
    }
    setSession(null, null)
    if (typeof window !== 'undefined') {
      window.dispatchEvent(new Event(REDIRECT_EVENT))
    }
  }, [setSession])

  const refresh = useCallback(async (): Promise<string | null> => {
    try {
      const res = await refreshRequest()
      setSession(res.user, res.access_token)
      return res.access_token
    } catch (err) {
      // Only a refused refresh ends the session. A network failure (the
      // server is restarting, the laptop is offline) keeps the user
      // signed in; the next attempt will tell.
      if ((err as { status?: number } | null)?.status === 401) {
        accessTokenRef.current = null
        setState({ user: null, isAuthenticating: false, error: null })
      }
      return null
    }
  }, [setSession])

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
    accessTokenRef.current = null
    setState({ user: null, isAuthenticating: false, error: null })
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
    void (async () => {
      try {
        await restoreSession()
      } finally {
        endSessionRestore()
      }
    })()
    async function restoreSession() {
      // `refresh` (via the bridge) sets the session itself on success.
      const token = await refreshAccessToken()
      if (token) return
      // POC convenience: in dev builds only, sign in with the account
      // from `front/.env.local` instead of showing the login screen.
      // `import.meta.env.DEV` is statically false in production, so
      // this branch and the credentials are stripped from the bundle.
      const devEmail = import.meta.env.VITE_DEV_LOGIN_EMAIL
      const devPassword = import.meta.env.VITE_DEV_LOGIN_PASSWORD
      if (import.meta.env.DEV && import.meta.env.MODE !== 'test' && devEmail && devPassword) {
        try {
          const res = await loginRequest(devEmail, devPassword)
          setSession(res.user, res.access_token)
          return
        } catch {
          // Fall through to the regular login screen.
        }
      }
      // No valid session — leave user null, stop the spinner.
      setState({ user: null, isAuthenticating: false, error: null })
    }
  }, [setSession])

  const value = useMemo<AuthContextValue>(
    () => ({
      ...state,
      isAuthenticated: state.user !== null,
      login,
      adoptSession,
      logout,
    }),
    [state, login, adoptSession, logout],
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

export const AUTH_REDIRECT_EVENT = REDIRECT_EVENT
