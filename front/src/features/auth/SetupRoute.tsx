import { useEffect, useRef, useState, type FormEvent } from 'react'
import { Navigate, useNavigate, useSearchParams } from 'react-router'
import { ApiError, completeSetupRequest, getSetupStatus, tooManyAttemptsMessage } from '@/lib/api'
import { useAuth } from '@/lib/auth'

const MIN_PASSWORD_LEN = 8

const inputClass =
  'rounded border border-input bg-background px-3 py-2 disabled:opacity-60 focus:outline-none focus:ring-1 focus:ring-ring'

function setupErrorMessage(err: unknown): string {
  const throttled = tooManyAttemptsMessage(err)
  if (throttled) return throttled
  if (err instanceof ApiError) {
    if (err.code === 'INVALID_SETUP_TOKEN') {
      return 'This setup code is not valid. Copy it again from the server log.'
    }
    if (err.status === 404) return 'This server is already set up. Log in instead.'
    if (err.status === 400) return err.message
  }
  return 'Setup failed. Check that the server is running and try again.'
}

/**
 * platform/deploy-self-hosted — first-start screen. A fresh install has
 * no account and no default password: whoever holds the one-time setup
 * code (printed in the server log, or by the installer) creates the
 * owner account here, then lands in the app signed in.
 */
export function SetupRoute() {
  const navigate = useNavigate()
  const [params] = useSearchParams()
  const { login, isAuthenticated, isAuthenticating } = useAuth()
  const [needsSetup, setNeedsSetup] = useState<boolean | null>(null)
  const [token, setToken] = useState(() => params.get('token') ?? '')
  const [email, setEmail] = useState('')
  const [password, setPassword] = useState('')
  const [confirm, setConfirm] = useState('')
  const [submitting, setSubmitting] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const errorRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    let cancelled = false
    getSetupStatus()
      .then((s) => {
        if (!cancelled) setNeedsSetup(s.needs_setup)
      })
      .catch(() => {
        // Server unreachable: keep the form, the submit will tell.
        if (!cancelled) setNeedsSetup(true)
      })
    return () => {
      cancelled = true
    }
  }, [])

  useEffect(() => {
    if (error && errorRef.current) errorRef.current.focus()
  }, [error])

  if (!isAuthenticating && isAuthenticated && !submitting) {
    return <Navigate to="/" replace />
  }
  if (needsSetup === false && !submitting) {
    return <Navigate to="/login" replace />
  }

  const handleSubmit = async (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault()
    setError(null)
    if (!token.trim() || !email || !password) {
      setError('The setup code, email and password are required.')
      return
    }
    if (password.length < MIN_PASSWORD_LEN) {
      setError(`The password needs at least ${MIN_PASSWORD_LEN} characters.`)
      return
    }
    if (password !== confirm) {
      setError('The two passwords do not match.')
      return
    }
    setSubmitting(true)
    try {
      await completeSetupRequest(token.trim(), email, password)
    } catch (err) {
      setSubmitting(false)
      setError(setupErrorMessage(err))
      return
    }
    try {
      await login(email, password)
      navigate('/', { replace: true })
    } catch {
      // The account exists; only the automatic sign-in failed.
      navigate('/login', { replace: true })
    }
  }

  return (
    <main className="flex min-h-screen items-center justify-center bg-background p-4">
      <form
        onSubmit={handleSubmit}
        className="flex w-full max-w-[420px] flex-col gap-4 rounded-md border border-border bg-card p-6 shadow-sm"
        aria-busy={submitting}
        noValidate
      >
        <h1 className="text-2xl font-bold">Set up Devotion</h1>
        <p className="text-sm text-muted-foreground">
          Create the owner account. It has full access to everything on this server, so choose a
          strong password.
        </p>

        <label className="flex flex-col gap-1 text-sm">
          <span>Setup code</span>
          <input
            type="text"
            name="token"
            autoComplete="off"
            spellCheck={false}
            value={token}
            onChange={(e) => setToken(e.target.value)}
            disabled={submitting}
            className={`${inputClass} font-mono`}
          />
          <span className="text-xs text-muted-foreground">
            Shown by the installer and in the server log.
          </span>
        </label>

        <label className="flex flex-col gap-1 text-sm">
          <span>Email</span>
          <input
            type="email"
            name="email"
            autoComplete="email"
            value={email}
            onChange={(e) => setEmail(e.target.value)}
            disabled={submitting}
            className={inputClass}
          />
        </label>

        <label className="flex flex-col gap-1 text-sm">
          <span>Password</span>
          <input
            type="password"
            name="password"
            autoComplete="new-password"
            minLength={MIN_PASSWORD_LEN}
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            disabled={submitting}
            className={inputClass}
          />
        </label>

        <label className="flex flex-col gap-1 text-sm">
          <span>Confirm password</span>
          <input
            type="password"
            name="confirm"
            autoComplete="new-password"
            value={confirm}
            onChange={(e) => setConfirm(e.target.value)}
            disabled={submitting}
            className={inputClass}
          />
        </label>

        <button
          type="submit"
          disabled={submitting}
          aria-busy={submitting}
          className="rounded bg-primary px-4 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90 disabled:opacity-60 focus:outline-none focus:ring-1 focus:ring-ring"
        >
          {submitting ? 'Creating the account…' : 'Create the owner account'}
        </button>

        <div
          ref={errorRef}
          role="alert"
          aria-live="polite"
          tabIndex={-1}
          className="min-h-[1.25rem] text-sm text-destructive focus:outline-none"
        >
          {error}
        </div>
      </form>
    </main>
  )
}
