import { useEffect } from 'react'
import { useLocation, useNavigate, type Location } from 'react-router'
import { getSetupStatus } from '@/lib/api'
import { useAuth } from '@/lib/auth'
import { LoginForm } from './LoginForm'

interface LoginLocationState {
  from?: string
}

/**
 * Story 4.1 — page-level wrapper around `<LoginForm>`. Reads
 * `location.state.from` so a successful login redirects back to the
 * route the user was trying to reach. If the user is already
 * authenticated, redirects to `/` immediately (no double-login).
 */
export function LoginRoute() {
  const navigate = useNavigate()
  const location = useLocation() as Location & {
    state: LoginLocationState | null
  }
  const { isAuthenticated, isAuthenticating } = useAuth()
  const from = location.state?.from ?? '/'

  useEffect(() => {
    if (!isAuthenticating && isAuthenticated) {
      navigate(from, { replace: true })
    }
  }, [isAuthenticated, isAuthenticating, from, navigate])

  // platform/deploy-self-hosted — a fresh install has no account to
  // log in to: send the visitor to the setup screen instead.
  useEffect(() => {
    if (isAuthenticating || isAuthenticated) return
    let cancelled = false
    void (async () => {
      try {
        const status = await getSetupStatus()
        if (!cancelled && status.needs_setup) navigate('/setup', { replace: true })
      } catch {
        // Unknown: keep the login form.
      }
    })()
    return () => {
      cancelled = true
    }
  }, [isAuthenticating, isAuthenticated, navigate])

  return (
    <main className="flex min-h-screen items-center justify-center bg-background p-4">
      <LoginForm onSuccess={() => navigate(from, { replace: true })} />
    </main>
  )
}
