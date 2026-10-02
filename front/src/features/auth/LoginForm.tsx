import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { passkeySignInOptions, passkeySignInRequest, tooManyAttemptsMessage } from '@/lib/api'
import {
  SheetCancelled,
  signInThroughSystemSheet,
  systemSheetSignInAvailable,
} from '@/lib/appSignIn'
import { useAuth } from '@/lib/auth'
import { getPasskey, isPasskeyCancel, passkeysSupported } from '@/lib/webauthn'
import { AskDeviceSignIn } from './AskDeviceSignIn'

interface LoginFormProps {
  /** Called after a successful sign-in. Defaults to a no-op. */
  onSuccess?: () => void
  /** False when the server cannot use passkeys: no passkey button. */
  passkeysAvailable?: boolean
  /** access/account-menu — ask for a passkey of this device as soon as
   *  the form shows (switch account), once. */
  autoStart?: boolean
  /** Called when the automatic request starts. */
  onAutoStarted?: () => void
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
export function LoginForm({
  onSuccess,
  passkeysAvailable = true,
  autoStart = false,
  onAutoStarted,
}: LoginFormProps = {}) {
  const { t } = useTranslation('auth')
  const { adoptSession } = useAuth()
  const [error, setError] = useState<string | null>(null)
  const [usingPasskey, setUsingPasskey] = useState(false)
  const [askingDevice, setAskingDevice] = useState(false)
  const errorRef = useRef<HTMLDivElement>(null)
  // access/sign-in-from-app — the iPhone app's own page cannot use a
  // passkey: it signs in through the system sheet instead.
  const viaSheet = passkeysAvailable && systemSheetSignInAvailable()
  const canUsePasskey = viaSheet || (passkeysAvailable && passkeysSupported())

  // a11y — move focus to the error region after a failed attempt.
  useEffect(() => {
    if (error && errorRef.current) {
      errorRef.current.focus()
    }
  }, [error])

  // `quiet`: a request nobody clicked for (switch account) says nothing
  // when it is dismissed, or refused for want of a click; the button is
  // right there.
  const signInWithPasskey = async (quiet = false) => {
    setError(null)
    setUsingPasskey(true)
    try {
      if (viaSheet) {
        adoptSession(await signInThroughSystemSheet())
      } else {
        const challenge = await passkeySignInOptions()
        const credential = await getPasskey(challenge.options)
        adoptSession(await passkeySignInRequest(challenge.ceremonyId, credential))
      }
      onSuccess?.()
    } catch (err) {
      const tooMany = tooManyAttemptsMessage(err)
      const cancelled = err instanceof SheetCancelled || isPasskeyCancel(err)
      if (quiet && !tooMany && cancelled) return
      setError(
        tooMany ??
          (cancelled
            ? t('login.passkeyCancelled')
            : viaSheet
              ? t('login.sheetFailed')
              : t('login.passkeyRejected')),
      )
    } finally {
      setUsingPasskey(false)
    }
  }

  // Guarded by a ref that survives StrictMode's remount: two ceremonies
  // at once would cancel each other.
  const autoStartedRef = useRef(false)
  useEffect(() => {
    if (!autoStart || !canUsePasskey || viaSheet || autoStartedRef.current) return
    autoStartedRef.current = true
    onAutoStarted?.()
    void signInWithPasskey(true)
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once, at the first chance
  }, [autoStart, canUsePasskey, viaSheet])

  if (askingDevice) {
    return <AskDeviceSignIn onBack={() => setAskingDevice(false)} onSignedIn={onSuccess} />
  }

  return (
    <div
      className="flex w-full max-w-[400px] flex-col gap-4 rounded-md border border-border bg-card p-6 shadow-sm"
      aria-busy={usingPasskey}
    >
      <h1 className="text-2xl font-bold">{t('login.title')}</h1>

      {canUsePasskey ? (
        <button
          type="button"
          onClick={() => void signInWithPasskey()}
          disabled={usingPasskey}
          aria-busy={usingPasskey}
          className={primaryClass}
        >
          {usingPasskey ? t('login.waitingForPasskey') : t('login.usePasskey')}
        </button>
      ) : (
        <p className="text-sm text-muted-foreground">
          {passkeysAvailable
            ? t('login.browserCannotUsePasskeys')
            : t('login.serverCannotUsePasskeys')}
        </p>
      )}

      <button
        type="button"
        onClick={() => setAskingDevice(true)}
        disabled={usingPasskey}
        className={canUsePasskey ? secondaryClass : primaryClass}
      >
        {t('login.askTrustedDevice')}
      </button>

      <p className="text-xs text-muted-foreground">{t('login.lostEverything')}</p>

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
