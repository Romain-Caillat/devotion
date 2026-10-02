import { useEffect, useRef, useState } from 'react'
import { useSearchParams } from 'react-router'
import { useTranslation } from 'react-i18next'
import { appSignInRequest, passkeySignInOptions, tooManyAttemptsMessage } from '@/lib/api'
import { callbackUrl, isChallenge, isState } from '@/lib/appSignIn'
import { getPasskey, isPasskeyCancel, passkeysSupported } from '@/lib/webauthn'

/**
 * access/sign-in-from-app — the page the installed app opens in the
 * system sign-in sheet. The person signs in here with their passkey (the
 * page is on the server's domain, so the passkey works); the server
 * answers with a one-time code bound to the app's challenge, and the
 * page sends it back to the app. This browser gets no session.
 */
export function AppSignInRoute() {
  const { t } = useTranslation('auth')
  const [params] = useSearchParams()
  const challenge = params.get('challenge') ?? ''
  const state = params.get('state') ?? ''
  const [busy, setBusy] = useState(false)
  const [returning, setReturning] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const errorRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    if (error && errorRef.current) errorRef.current.focus()
  }, [error])

  const blocked =
    !isChallenge(challenge) || !isState(state)
      ? t('appSignIn.badLink')
      : !passkeysSupported()
        ? t('appSignIn.cannotUsePasskeys')
        : null

  const signIn = async () => {
    setError(null)
    setBusy(true)
    try {
      const start = await passkeySignInOptions()
      const credential = await getPasskey(start.options)
      const { code } = await appSignInRequest(start.ceremonyId, credential, challenge)
      setReturning(true)
      window.location.assign(callbackUrl(code, state))
    } catch (err) {
      setBusy(false)
      setError(
        tooManyAttemptsMessage(err) ??
          (isPasskeyCancel(err) ? t('login.passkeyCancelled') : t('login.passkeyRejected')),
      )
    }
  }

  return (
    <main className="flex min-h-screen flex-col items-center justify-center gap-4 bg-background p-4">
      <div
        className="flex w-full max-w-[420px] flex-col gap-4 rounded-md border border-border bg-card p-6 shadow-sm"
        aria-busy={busy}
      >
        <h1 className="text-2xl font-bold">{t('appSignIn.title')}</h1>
        <p className="text-sm text-muted-foreground">{t('appSignIn.intro')}</p>

        {returning ? (
          <p role="status" className="text-sm">
            {t('appSignIn.returning')}
          </p>
        ) : (
          <button
            type="button"
            onClick={() => void signIn()}
            disabled={busy || blocked !== null}
            aria-busy={busy}
            className="rounded bg-primary px-4 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90 disabled:opacity-60 focus:outline-none focus:ring-1 focus:ring-ring"
          >
            {busy ? t('login.waitingForPasskey') : t('login.usePasskey')}
          </button>
        )}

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
