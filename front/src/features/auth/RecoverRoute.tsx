import { useEffect, useRef, useState } from 'react'
import { useNavigate, useSearchParams } from 'react-router'
import {
  ApiError,
  beginRecoveryRequest,
  finishRecoveryRequest,
  tooManyAttemptsMessage,
} from '@/lib/api'
import { useAuth } from '@/lib/auth'
import { createPasskey, isPasskeyCancel, passkeysSupported } from '@/lib/webauthn'

const SPENT =
  'This recovery link was already used, has expired or was replaced by a newer one. Ask whoever runs the server for a new one.'

function recoveryErrorMessage(err: unknown): string {
  const throttled = tooManyAttemptsMessage(err)
  if (throttled) return throttled
  if (isPasskeyCancel(err)) {
    return 'No passkey was created. Try again, and confirm with Face ID, Touch ID or your security key.'
  }
  if (err instanceof ApiError) {
    if (err.code === 'INVALID_RECOVERY_LINK') return SPENT
    if (err.code === 'PASSKEYS_UNAVAILABLE' || err.message === 'PASSKEYS_UNAVAILABLE') {
      return 'This server cannot use passkeys yet. Open the link at the server’s https:// address.'
    }
    if (err.status === 401) return 'The passkey was not accepted. Try again.'
    if (err.status === 400) return err.message
  }
  return 'Recovery failed. Check that the server is running and try again.'
}

/**
 * access/sign-in-without-password — the page a recovery link opens.
 * Whoever runs the server mints the link (`devotion-server recover
 * <email>`) for someone who lost every passkey and trusted device.
 * Here that browser registers a new passkey for the account, which
 * signs it in as a trusted device. The link works once, for 15 minutes.
 */
export function RecoverRoute() {
  const navigate = useNavigate()
  const [params] = useSearchParams()
  const { adoptSession } = useAuth()
  const token = params.get('token')?.trim() ?? ''
  const [submitting, setSubmitting] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const errorRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    if (error && errorRef.current) errorRef.current.focus()
  }, [error])

  const blocked = !token
    ? 'This link is incomplete. Copy the whole recovery link again.'
    : !passkeysSupported()
      ? 'This browser cannot create a passkey here. Open the link at the server’s https:// address in an up-to-date browser.'
      : null

  const recover = async () => {
    setError(null)
    setSubmitting(true)
    try {
      // The passkey prompt needs the click that started it: the
      // challenge is fetched now, not when the page loads.
      const start = await beginRecoveryRequest(token)
      const credential = await createPasskey(start.options)
      adoptSession(await finishRecoveryRequest(start.ceremonyId, credential))
      navigate('/', { replace: true })
    } catch (err) {
      setSubmitting(false)
      setError(recoveryErrorMessage(err))
    }
  }

  return (
    <main className="flex min-h-screen items-center justify-center bg-background p-4">
      <div
        className="flex w-full max-w-[420px] flex-col gap-4 rounded-md border border-border bg-card p-6 shadow-sm"
        aria-busy={submitting}
      >
        <h1 className="text-2xl font-bold">Recover your account</h1>
        <p className="text-sm text-muted-foreground">
          Create a new passkey on this device (Face ID, Touch ID, Windows Hello or a security key
          such as a YubiKey). You are then signed in, and this device becomes a trusted one. Your
          other passkeys and devices stay: remove the lost ones afterwards.
        </p>

        <button
          type="button"
          onClick={() => void recover()}
          disabled={submitting || blocked !== null}
          aria-busy={submitting}
          className="rounded bg-primary px-4 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90 disabled:opacity-60 focus:outline-none focus:ring-1 focus:ring-ring"
        >
          {submitting ? 'Waiting for your passkey…' : 'Create a new passkey'}
        </button>

        <div
          ref={errorRef}
          role="alert"
          aria-live="polite"
          tabIndex={-1}
          className="min-h-[1.25rem] text-sm text-destructive focus:outline-none"
        >
          {error ?? blocked}
        </div>
      </div>
    </main>
  )
}
