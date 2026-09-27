import { useEffect, useState } from 'react'
import { useLocation, useNavigate, type Location } from 'react-router'
import { getSetupStatus } from '@/lib/api'
import { useAuth } from '@/lib/auth'
import { LanguagePicker } from '@/components/LanguagePicker'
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
  // access/sign-in-without-password — a server without a usable passkey
  // address offers no passkey button (it could only fail).
  const [serverPasskeys, setServerPasskeys] = useState(true)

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
        if (cancelled) return
        if (status.needs_setup) navigate('/setup', { replace: true })
        else setServerPasskeys(status.passkeys !== false)
      } catch {
        // Unknown: keep the login form.
      }
    })()
    return () => {
      cancelled = true
    }
  }, [isAuthenticating, isAuthenticated, navigate])

  return (
    <main className="flex min-h-screen flex-col items-center justify-center gap-4 bg-background p-4">
      <LoginForm
        passkeysAvailable={serverPasskeys}
        onSuccess={() => navigate(from, { replace: true })}
      />
      <LanguagePicker />
    </main>
  )
}
