import { useEffect, useRef, useState, type FormEvent } from 'react'
import { passkeySignInOptions, passkeySignInRequest, tooManyAttemptsMessage } from '@/lib/api'
import { useAuth } from '@/lib/auth'
import { getPasskey, isPasskeyCancel, passkeysSupported } from '@/lib/webauthn'
import { AskDeviceSignIn } from './AskDeviceSignIn'

interface LoginFormProps {
  /** Called after a successful login. Defaults to a no-op. */
  onSuccess?: () => void
  /** False when the server cannot use passkeys: no passkey button. */
  passkeysAvailable?: boolean
}

const linkClass =
  'self-start text-sm text-muted-foreground underline-offset-2 hover:text-foreground hover:underline focus:outline-none focus:ring-1 focus:ring-ring disabled:opacity-60'

/**
 * Story 4.1 — login form. Email + password + submit + accessible
 * error region. Focus moves to the error region on a failed submit
 * (a11y). Submit is disabled while the request is in flight.
 *
 * access/sign-in-without-password — a passkey signs in without any
 * email (the authenticator says whose it is), on any device. A device
 * without one asks a trusted device of the account to let it in.
 * The password stays, for accounts that still have one.
 */
export function LoginForm({ onSuccess, passkeysAvailable = true }: LoginFormProps = {}) {
  const { login, adoptSession, isAuthenticating, error } = useAuth()
  const [email, setEmail] = useState('')
  const [password, setPassword] = useState('')
  const [localError, setLocalError] = useState<string | null>(null)
  const [usingPasskey, setUsingPasskey] = useState(false)
  const [askingDevice, setAskingDevice] = useState(false)
  const errorRef = useRef<HTMLDivElement>(null)
  const canUsePasskey = passkeysAvailable && passkeysSupported()

  const submitting = isAuthenticating || usingPasskey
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

  const signInWithPasskey = async () => {
    setLocalError(null)
    setUsingPasskey(true)
    try {
      const challenge = await passkeySignInOptions()
      const credential = await getPasskey(challenge.options)
      adoptSession(await passkeySignInRequest(challenge.ceremonyId, credential))
      onSuccess?.()
    } catch (err) {
      setLocalError(
        tooManyAttemptsMessage(err) ??
          (isPasskeyCancel(err)
            ? 'No passkey was used. Try again, or ask one of your devices.'
            : 'This passkey was not accepted. Use another one, or ask one of your devices.'),
      )
    } finally {
      setUsingPasskey(false)
    }
  }

  if (askingDevice) {
    return <AskDeviceSignIn onBack={() => setAskingDevice(false)} onSignedIn={onSuccess} />
  }

  return (
    <form
      onSubmit={handleSubmit}
      className="flex w-full max-w-[400px] flex-col gap-4 rounded-md border border-border bg-card p-6 shadow-sm"
      aria-busy={submitting}
      noValidate
    >
      <h1 className="text-2xl font-bold">Log in to Devotion</h1>

      {canUsePasskey && (
        <>
          <button
            type="button"
            onClick={() => void signInWithPasskey()}
            disabled={submitting}
            aria-busy={usingPasskey}
            className="rounded bg-primary px-4 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90 disabled:opacity-60 focus:outline-none focus:ring-1 focus:ring-ring"
          >
            {usingPasskey ? 'Waiting for your passkey…' : 'Use a passkey'}
          </button>
          <p className="text-center text-xs text-muted-foreground">or with a password</p>
        </>
      )}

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
        {isAuthenticating ? 'Logging in…' : 'Log in'}
      </button>

      <button
        type="button"
        onClick={() => setAskingDevice(true)}
        disabled={submitting}
        className={linkClass}
      >
        No passkey on this device? Ask one of your devices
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
