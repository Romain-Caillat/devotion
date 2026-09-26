import { useEffect, useRef, useState, type FormEvent } from 'react'
import { tooManyAttemptsMessage } from '@/lib/api'
import { useAuth } from '@/lib/auth'

interface LoginFormProps {
  /** Called after a successful login. Defaults to a no-op. */
  onSuccess?: () => void
}

/**
 * Story 4.1 — login form. Email + password + submit + accessible
 * error region. Focus moves to the error region on a failed submit
 * (a11y). Submit is disabled while the request is in flight.
 */
export function LoginForm({ onSuccess }: LoginFormProps = {}) {
  const { login, isAuthenticating, error } = useAuth()
  const [email, setEmail] = useState('')
  const [password, setPassword] = useState('')
  const [localError, setLocalError] = useState<string | null>(null)
  const errorRef = useRef<HTMLDivElement>(null)

  const submitting = isAuthenticating
  const visibleError = localError ?? error

  // a11y — move focus to the error region after a failed attempt.
  useEffect(() => {
    if (visibleError && errorRef.current) {
      errorRef.current.focus()
    }
  }, [visibleError])

  const handleSubmit = async (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault()
    setLocalError(null)
    if (!email || !password) {
      setLocalError('Email and password are required.')
      return
    }
    try {
      await login(email, password)
      onSuccess?.()
    } catch (err) {
      setLocalError(tooManyAttemptsMessage(err) ?? 'Invalid email or password.')
    }
  }

  return (
    <form
      onSubmit={handleSubmit}
      className="flex w-full max-w-[400px] flex-col gap-4 rounded-md border border-border bg-card p-6 shadow-sm"
      aria-busy={submitting}
      noValidate
    >
      <h1 className="text-2xl font-bold">Log in to Devotion</h1>

      <label className="flex flex-col gap-1 text-sm">
        <span>Email</span>
        <input
          type="email"
          name="email"
          autoComplete="email"
          required
          value={email}
          onChange={(e) => setEmail(e.target.value)}
          disabled={submitting}
          className="rounded border border-input bg-background px-3 py-2 disabled:opacity-60 focus:outline-none focus:ring-1 focus:ring-ring"
          aria-label="Email"
        />
      </label>

      <label className="flex flex-col gap-1 text-sm">
        <span>Password</span>
        <input
          type="password"
          name="password"
          autoComplete="current-password"
          minLength={8}
          required
          value={password}
          onChange={(e) => setPassword(e.target.value)}
          disabled={submitting}
          className="rounded border border-input bg-background px-3 py-2 disabled:opacity-60 focus:outline-none focus:ring-1 focus:ring-ring"
          aria-label="Password"
        />
      </label>

      <button
        type="submit"
        disabled={submitting}
        aria-busy={submitting}
        className="rounded bg-primary px-4 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90 disabled:opacity-60 focus:outline-none focus:ring-1 focus:ring-ring"
      >
        {submitting ? 'Logging in…' : 'Log in'}
      </button>

      <div
        ref={errorRef}
        role="alert"
        aria-live="polite"
        tabIndex={-1}
        className="min-h-[1.25rem] text-sm text-destructive focus:outline-none"
      >
        {visibleError}
      </div>
    </form>
  )
}
