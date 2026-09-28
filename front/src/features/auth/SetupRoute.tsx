import { useEffect, useRef, useState, type FormEvent } from 'react'
import { Navigate, useNavigate, useSearchParams } from 'react-router'
import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'
import { LanguagePicker } from '@/components/LanguagePicker'
import {
  ApiError,
  beginSetupRequest,
  finishSetupRequest,
  getSetupStatus,
  tooManyAttemptsMessage,
} from '@/lib/api'
import { useAuth } from '@/lib/auth'
import { apiErrorMessage } from '@/lib/errorMessages'
import { createPasskey, isPasskeyCancel, passkeysSupported } from '@/lib/webauthn'

const inputClass =
  'rounded border border-input bg-background px-3 py-2 disabled:opacity-60 focus:outline-none focus:ring-1 focus:ring-ring'

function setupErrorMessage(err: unknown): string {
  const throttled = tooManyAttemptsMessage(err)
  if (throttled) return throttled
  if (isPasskeyCancel(err)) {
    return i18n.t('auth:passkeyNotCreated')
  }
  if (err instanceof ApiError) {
    if (err.code === 'INVALID_SETUP_TOKEN') return i18n.t('auth:errors.INVALID_SETUP_TOKEN')
    if (err.code === 'PASSKEYS_UNAVAILABLE' || err.message === 'PASSKEYS_UNAVAILABLE') {
      return i18n.t('auth:setup.unavailable')
    }
    if (err.status === 404) return i18n.t('auth:setup.alreadySetUp')
    if (err.status === 401) return i18n.t('auth:setup.passkeyRejected')
    const known = apiErrorMessage(err, 'auth')
    if (known) return known
  }
  return i18n.t('auth:setup.failed')
}

/**
 * platform/deploy-self-hosted — first-start screen. A fresh install has
 * no account and no default password: whoever holds the one-time setup
 * code (printed in the server log, or by the installer) creates the
 * owner account here with a passkey (access/sign-in-without-password),
 * then lands in the app signed in, on a trusted device.
 */
export function SetupRoute() {
  const { t } = useTranslation('auth')
  const navigate = useNavigate()
  const [params] = useSearchParams()
  const { adoptSession, isAuthenticated, isAuthenticating } = useAuth()
  const [needsSetup, setNeedsSetup] = useState<boolean | null>(null)
  const [serverPasskeys, setServerPasskeys] = useState(true)
  const [token, setToken] = useState(() => params.get('token') ?? '')
  const [email, setEmail] = useState('')
  const [submitting, setSubmitting] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const errorRef = useRef<HTMLDivElement>(null)
  const browserPasskeys = passkeysSupported()

  useEffect(() => {
    let cancelled = false
    getSetupStatus()
      .then((s) => {
        if (cancelled) return
        setNeedsSetup(s.needs_setup)
        setServerPasskeys(s.passkeys !== false)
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

  const blocked = !serverPasskeys
    ? t('setup.unavailable')
    : !browserPasskeys
      ? t('setup.browserCannotCreate')
      : null

  const handleSubmit = async (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault()
    setError(null)
    if (blocked) {
      setError(blocked)
      return
    }
    if (!token.trim() || !email.trim()) {
      setError(t('setup.required'))
      return
    }
    setSubmitting(true)
    try {
      const challenge = await beginSetupRequest(token.trim(), email.trim())
      const credential = await createPasskey(challenge.options)
      const session = await finishSetupRequest(challenge.ceremonyId, credential)
      adoptSession(session)
      navigate('/', { replace: true })
    } catch (err) {
      setSubmitting(false)
      setError(setupErrorMessage(err))
    }
  }

  return (
    <main className="flex min-h-screen flex-col items-center justify-center gap-4 bg-background p-4">
      <form
        onSubmit={handleSubmit}
        className="flex w-full max-w-[420px] flex-col gap-4 rounded-md border border-border bg-card p-6 shadow-sm"
        aria-busy={submitting}
        noValidate
      >
        <h1 className="text-2xl font-bold">{t('setup.title')}</h1>
        <p className="text-sm text-muted-foreground">{t('setup.intro')}</p>

        <label className="flex flex-col gap-1 text-sm">
          <span>{t('setup.codeLabel')}</span>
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
          <span className="text-xs text-muted-foreground">{t('setup.codeHint')}</span>
        </label>

        <label className="flex flex-col gap-1 text-sm">
          <span>{t('setup.emailLabel')}</span>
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

        <button
          type="submit"
          disabled={submitting || blocked !== null}
          aria-busy={submitting}
          className="rounded bg-primary px-4 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90 disabled:opacity-60 focus:outline-none focus:ring-1 focus:ring-ring"
        >
          {submitting ? t('setup.submitting') : t('setup.submit')}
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
      </form>
      <LanguagePicker />
    </main>
  )
}
