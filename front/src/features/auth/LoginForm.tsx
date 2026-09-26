import { useEffect, useRef, useState } from 'react'
import { passkeySignInOptions, passkeySignInRequest, tooManyAttemptsMessage } from '@/lib/api'
import { useAuth } from '@/lib/auth'
import { getPasskey, isPasskeyCancel, passkeysSupported } from '@/lib/webauthn'
import { AskDeviceSignIn } from './AskDeviceSignIn'

interface LoginFormProps {
  /** Called after a successful sign-in. Defaults to a no-op. */
  onSuccess?: () => void
  /** False when the server cannot use passkeys: no passkey button. */
  passkeysAvailable?: boolean
}

const primaryClass =
  'rounded bg-primary px-4 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90 disabled:opacity-60 focus:outline-none focus:ring-1 focus:ring-ring'
const secondaryClass =
  'rounded border border-input bg-background px-4 py-2 text-sm font-medium hover:bg-accent disabled:opacity-60 focus:outline-none focus:ring-1 focus:ring-ring'

/**
 * access/sign-in-without-password — the sign-in screen. There is no
 * password: a passkey signs in without any email (the authenticator
 * says whose it is), on any device; a device without one asks a
 * trusted device of the account to let it in. Whoever lost every
 * passkey and device gets a recovery link from the server's operator.
 * Focus moves to the error region after a failed attempt (a11y).
 */
export function LoginForm({ onSuccess, passkeysAvailable = true }: LoginFormProps = {}) {
  const { adoptSession } = useAuth()
  const [error, setError] = useState<string | null>(null)
  const [usingPasskey, setUsingPasskey] = useState(false)
  const [askingDevice, setAskingDevice] = useState(false)
  const errorRef = useRef<HTMLDivElement>(null)
  const canUsePasskey = passkeysAvailable && passkeysSupported()

  // a11y — move focus to the error region after a failed attempt.
  useEffect(() => {
    if (error && errorRef.current) {
      errorRef.current.focus()
    }
  }, [error])

  const signInWithPasskey = async () => {
    setError(null)
    setUsingPasskey(true)
    try {
      const challenge = await passkeySignInOptions()
      const credential = await getPasskey(challenge.options)
      adoptSession(await passkeySignInRequest(challenge.ceremonyId, credential))
      onSuccess?.()
    } catch (err) {
      setError(
        tooManyAttemptsMessage(err) ??
          (isPasskeyCancel(err)
            ? 'No passkey was used. Try again, or ask a trusted device.'
            : 'This passkey was not accepted. Use another one, or ask a trusted device.'),
      )
    } finally {
      setUsingPasskey(false)
    }
  }

  if (askingDevice) {
    return <AskDeviceSignIn onBack={() => setAskingDevice(false)} onSignedIn={onSuccess} />
  }

  return (
    <div
      className="flex w-full max-w-[400px] flex-col gap-4 rounded-md border border-border bg-card p-6 shadow-sm"
      aria-busy={usingPasskey}
    >
      <h1 className="text-2xl font-bold">Log in to Devotion</h1>

      {canUsePasskey ? (
        <button
          type="button"
          onClick={() => void signInWithPasskey()}
          disabled={usingPasskey}
          aria-busy={usingPasskey}
          className={primaryClass}
        >
          {usingPasskey ? 'Waiting for your passkey…' : 'Use a passkey'}
        </button>
      ) : (
        <p className="text-sm text-muted-foreground">
          {passkeysAvailable
            ? 'This browser cannot use passkeys here. Ask a trusted device to let it in.'
            : 'This server cannot use passkeys yet. Ask a trusted device to let this one in.'}
        </p>
      )}

      <button
        type="button"
        onClick={() => setAskingDevice(true)}
        disabled={usingPasskey}
        className={canUsePasskey ? secondaryClass : primaryClass}
      >
        Ask a trusted device
      </button>

      <p className="text-xs text-muted-foreground">
        Lost every passkey and device? Whoever runs the server can create a one-time recovery
        link for you.
      </p>

      <div
        ref={errorRef}
        role="alert"
        aria-live="polite"
        tabIndex={-1}
        className="min-h-[1.25rem] text-sm text-destructive focus:outline-none"
      >
        {error}
      </div>
    </div>
  )
}
