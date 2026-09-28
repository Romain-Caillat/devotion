import { useEffect, useRef, useState } from 'react'
import { useNavigate, useSearchParams } from 'react-router'
import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'
import { LanguagePicker } from '@/components/LanguagePicker'
import {
  ApiError,
  beginRecoveryRequest,
  finishRecoveryRequest,
  tooManyAttemptsMessage,
} from '@/lib/api'
import { useAuth } from '@/lib/auth'
import { apiErrorMessage } from '@/lib/errorMessages'
import { createPasskey, isPasskeyCancel, passkeysSupported } from '@/lib/webauthn'

function recoveryErrorMessage(err: unknown): string {
  const throttled = tooManyAttemptsMessage(err)
  if (throttled) return throttled
  if (isPasskeyCancel(err)) {
    return i18n.t('auth:passkeyNotCreated')
  }
  if (err instanceof ApiError) {
    if (err.code === 'INVALID_RECOVERY_LINK') return i18n.t('auth:errors.INVALID_RECOVERY_LINK')
    if (err.code === 'PASSKEYS_UNAVAILABLE' || err.message === 'PASSKEYS_UNAVAILABLE') {
      return i18n.t('auth:recover.unavailable')
    }
    if (err.status === 401) return i18n.t('auth:recover.passkeyRejected')
    const known = apiErrorMessage(err, 'auth')
    if (known) return known
  }
  return i18n.t('auth:recover.failed')
}

/**
 * access/sign-in-without-password — the page a recovery link opens.
 * Whoever runs the server mints the link (`devotion-server recover
 * <email>`) for someone who lost every passkey and trusted device.
 * Here that browser registers a new passkey for the account, which
 * signs it in as a trusted device. The link works once, for 15 minutes.
 */
export function RecoverRoute() {
  const { t } = useTranslation('auth')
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
    ? t('recover.incomplete')
    : !passkeysSupported()
      ? t('recover.browserCannotCreate')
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
    <main className="flex min-h-screen flex-col items-center justify-center gap-4 bg-background p-4">
      <div
        className="flex w-full max-w-[420px] flex-col gap-4 rounded-md border border-border bg-card p-6 shadow-sm"
        aria-busy={submitting}
      >
        <h1 className="text-2xl font-bold">{t('recover.title')}</h1>
        <p className="text-sm text-muted-foreground">{t('recover.intro')}</p>

        <button
          type="button"
          onClick={() => void recover()}
          disabled={submitting || blocked !== null}
          aria-busy={submitting}
          className="rounded bg-primary px-4 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90 disabled:opacity-60 focus:outline-none focus:ring-1 focus:ring-ring"
        >
          {submitting ? t('recover.submitting') : t('recover.submit')}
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
      <LanguagePicker />
    </main>
  )
}
