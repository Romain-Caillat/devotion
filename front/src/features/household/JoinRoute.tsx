import { useEffect, useRef, useState } from 'react'
import { useNavigate, useSearchParams } from 'react-router'
import { useTranslation } from 'react-i18next'
import { LanguagePicker } from '@/components/LanguagePicker'
import {
  beginJoinRequest,
  collectJoinRequest,
  finishJoinRequest,
  tooManyAttemptsMessage,
  type JoinRequest,
} from '@/lib/api'
import { useAuth } from '@/lib/auth'
import { apiErrorMessage } from '@/lib/errorMessages'
import { forgetPairedDevice } from '@/lib/pairedDevice'
import { createPasskey, isPasskeyCancel, passkeysSupported } from '@/lib/webauthn'

/** How often the waiting device asks whether it was let in. */
export const JOIN_COLLECT_INTERVAL_MS = 2000

/**
 * The code is spent once the passkey is registered: a reload while
 * waiting must find the request again, or the person would be stranded
 * until the administrator re-invites. Kept for this tab only.
 */
const PENDING_KEY = 'devotion.householdJoin'

interface Pending extends JoinRequest {
  code: string
}

function readPending(code: string): JoinRequest | null {
  try {
    const raw = sessionStorage.getItem(PENDING_KEY)
    if (!raw) return null
    const saved = JSON.parse(raw) as Pending
    if (saved.code !== code || Date.parse(saved.expiresAt) <= Date.now()) return null
    return { secret: saved.secret, matchNumber: saved.matchNumber, expiresAt: saved.expiresAt }
  } catch {
    return null
  }
}

function writePending(value: Pending | null) {
  try {
    if (value) sessionStorage.setItem(PENDING_KEY, JSON.stringify(value))
    else sessionStorage.removeItem(PENDING_KEY)
  } catch {
    // Storage blocked: the page still works, a reload just loses the wait.
  }
}

type Step = { kind: 'start' } | { kind: 'waiting'; request: JoinRequest } | { kind: 'closed' }

/**
 * access/manage-household — the page an invitation link opens, on the
 * invited person's own device. They create their passkey here (that
 * spends the link), then show the four-digit number to the
 * administrator, who types it and approves. This page keeps asking;
 * once approved it lands signed in.
 */
export function JoinRoute() {
  const { t } = useTranslation('household')
  const navigate = useNavigate()
  const [params] = useSearchParams()
  const { adoptSession } = useAuth()
  const code = params.get('code')?.trim() ?? ''
  const [step, setStep] = useState<Step>(() => {
    const saved = code ? readPending(code) : null
    return saved ? { kind: 'waiting', request: saved } : { kind: 'start' }
  })
  const [invitee, setInvitee] = useState<{ name: string; email: string } | null>(null)
  const [submitting, setSubmitting] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const errorRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    if (error && errorRef.current) errorRef.current.focus()
  }, [error])

  const blocked = !code
    ? t('join.incomplete')
    : !passkeysSupported()
      ? t('join.browserCannotCreate')
      : null

  // Poll while waiting. One request in flight at a time; the session is
  // handed out once, so a late tick after unmount must not fire.
  const request = step.kind === 'waiting' ? step.request : null
  useEffect(() => {
    if (!request) return
    let stopped = false
    let timer: ReturnType<typeof setTimeout> | undefined
    const close = () => {
      writePending(null)
      setStep({ kind: 'closed' })
    }
    const tick = async () => {
      if (stopped) return
      if (Date.parse(request.expiresAt) <= Date.now()) {
        close()
        return
      }
      try {
        const answer = await collectJoinRequest(request.secret)
        if (stopped) return
        if (answer.status === 'approved') {
          stopped = true
          writePending(null)
          forgetPairedDevice()
          adoptSession(answer)
          navigate('/', { replace: true })
          return
        }
        if (answer.status === 'closed') {
          close()
          return
        }
      } catch {
        // A network blip: keep asking until the request expires.
      }
      if (!stopped) timer = setTimeout(() => void tick(), JOIN_COLLECT_INTERVAL_MS)
    }
    timer = setTimeout(() => void tick(), JOIN_COLLECT_INTERVAL_MS)
    return () => {
      stopped = true
      if (timer) clearTimeout(timer)
    }
  }, [request, navigate, adoptSession])

  const join = async () => {
    setError(null)
    setSubmitting(true)
    try {
      // The passkey prompt needs the click that started it: the
      // challenge is fetched now, not when the page loads.
      const start = await beginJoinRequest(code)
      setInvitee({ name: start.name, email: start.email })
      const credential = await createPasskey(start.options)
      const requested = await finishJoinRequest(start.ceremonyId, credential)
      writePending({ ...requested, code })
      setStep({ kind: 'waiting', request: requested })
    } catch (err) {
      setError(
        tooManyAttemptsMessage(err) ??
          (isPasskeyCancel(err) ? t('join.passkeyNotCreated') : null) ??
          apiErrorMessage(err, 'household') ??
          t('join.failed'),
      )
    } finally {
      setSubmitting(false)
    }
  }

  return (
    <main className="flex min-h-screen flex-col items-center justify-center gap-4 bg-background p-4">
      <div
        className="flex w-full max-w-[420px] flex-col gap-4 rounded-md border border-border bg-card p-6 shadow-sm"
        aria-busy={submitting}
      >
        <h1 className="text-2xl font-bold">{t('join.title')}</h1>

        {step.kind === 'start' && (
          <>
            {invitee && <p className="text-sm">{t('join.welcome', invitee)}</p>}
            <p className="text-sm text-muted-foreground">{t('join.intro')}</p>
            <button
              type="button"
              onClick={() => void join()}
              disabled={submitting || blocked !== null}
              className="rounded bg-primary px-4 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90 disabled:opacity-60 focus:outline-none focus:ring-1 focus:ring-ring"
            >
              {submitting ? t('join.submitting') : t('join.submit')}
            </button>
          </>
        )}

        {step.kind === 'waiting' && (
          <div className="flex flex-col items-center gap-3 text-center" data-testid="join-waiting">
            <p className="text-sm text-muted-foreground">{t('join.typeThisNumber')}</p>
            <p
              className="font-mono text-6xl font-bold tracking-widest"
              aria-label={t('join.numberLabel', { number: String(step.request.matchNumber).padStart(4, '0') })}
            >
              {String(step.request.matchNumber).padStart(4, '0')}
            </p>
            <p className="text-sm text-muted-foreground" role="status">
              {t('join.waiting')}
            </p>
          </div>
        )}

        {step.kind === 'closed' && (
          <p className="text-sm" role="status">
            {t('join.closed')}
          </p>
        )}

        <div
          ref={errorRef}
          role="alert"
          aria-live="polite"
          tabIndex={-1}
          className="min-h-[1.25rem] text-sm text-destructive focus:outline-none"
        >
          {error ?? (step.kind === 'start' ? blocked : null)}
        </div>
      </div>
      <LanguagePicker />
    </main>
  )
}
