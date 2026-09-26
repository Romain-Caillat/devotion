import { useEffect, useRef, useState, type FormEvent } from 'react'
import { useNavigate } from 'react-router'
import {
  collectDeviceSignInRequest,
  createDeviceSignInRequest,
  tooManyAttemptsMessage,
  type DeviceSignInRequest,
} from '@/lib/api'
import { useAuth } from '@/lib/auth'
import { forgetPairedDevice, rememberPairedDevice } from '@/lib/pairedDevice'

/** How often the waiting device asks whether it was let in. */
export const COLLECT_INTERVAL_MS = 2000

const inputClass =
  'rounded border border-input bg-background px-3 py-2 disabled:opacity-60 focus:outline-none focus:ring-1 focus:ring-ring'
const primaryClass =
  'rounded bg-primary px-4 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90 disabled:opacity-60 focus:outline-none focus:ring-1 focus:ring-ring'
const linkClass =
  'self-start text-sm text-muted-foreground underline-offset-2 hover:text-foreground hover:underline focus:outline-none focus:ring-1 focus:ring-ring'

type Step =
  | { kind: 'email' }
  | { kind: 'waiting'; request: DeviceSignInRequest }
  | { kind: 'closed' }

/**
 * access/sign-in-without-password — a new device without a passkey asks
 * to be let in. It shows a two-digit number; a trusted device of the
 * account where Devotion is open shows the same number and approves
 * with Face ID or a security key. Meanwhile this device keeps asking
 * with its secret. A refusal, an expiry and an unknown email all end
 * the same way: nothing, and no hint which.
 */
export function AskDeviceSignIn({
  onBack,
  onSignedIn,
}: {
  onBack: () => void
  onSignedIn?: () => void
}) {
  const navigate = useNavigate()
  const { adoptSession } = useAuth()
  const [email, setEmail] = useState('')
  const [step, setStep] = useState<Step>({ kind: 'email' })
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const errorRef = useRef<HTMLDivElement>(null)
  // The caller's callback may change identity every render; polling
  // must not restart for that.
  const onSignedInRef = useRef(onSignedIn)
  onSignedInRef.current = onSignedIn

  useEffect(() => {
    if (error && errorRef.current) errorRef.current.focus()
  }, [error])

  // Poll while waiting. One request in flight at a time; the answer is
  // single-use (the session is handed out once), so a late tick after
  // unmount must not fire.
  const request = step.kind === 'waiting' ? step.request : null
  useEffect(() => {
    if (!request) return
    let stopped = false
    let timer: ReturnType<typeof setTimeout> | undefined
    const tick = async () => {
      if (stopped) return
      if (Date.parse(request.expiresAt) <= Date.now()) {
        setStep({ kind: 'closed' })
        return
      }
      try {
        const answer = await collectDeviceSignInRequest(request.secret)
        if (stopped) return
        if (answer.status === 'approved') {
          stopped = true
          if (answer.kind === 'restricted') {
            rememberPairedDevice({ id: answer.deviceId, name: answer.name })
            navigate('/device', { replace: true })
          } else {
            forgetPairedDevice()
            adoptSession(answer)
            onSignedInRef.current?.()
          }
          return
        }
        if (answer.status === 'closed') {
          setStep({ kind: 'closed' })
          return
        }
      } catch {
        // A network blip: keep asking until the request expires.
      }
      if (!stopped) timer = setTimeout(() => void tick(), COLLECT_INTERVAL_MS)
    }
    timer = setTimeout(() => void tick(), COLLECT_INTERVAL_MS)
    return () => {
      stopped = true
      if (timer) clearTimeout(timer)
    }
  }, [request, navigate, adoptSession])

  const ask = async (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault()
    setError(null)
    if (!email.trim()) {
      setError('Enter the email of your account.')
      return
    }
    setBusy(true)
    try {
      setStep({ kind: 'waiting', request: await createDeviceSignInRequest(email.trim()) })
    } catch (err) {
      setError(tooManyAttemptsMessage(err) ?? 'Could not send the request. Check the connection and try again.')
    } finally {
      setBusy(false)
    }
  }

  return (
    <form
      onSubmit={ask}
      className="flex w-full max-w-[400px] flex-col gap-4 rounded-md border border-border bg-card p-6 shadow-sm"
      aria-busy={busy}
      noValidate
    >
      <h1 className="text-2xl font-bold">Ask one of your devices</h1>

      {step.kind === 'email' && (
        <>
          <p className="text-sm text-muted-foreground">
            A phone or computer where you are already signed in to Devotion can let this device
            in. Keep Devotion open on it.
          </p>
          <label className="flex flex-col gap-1 text-sm">
            <span>Email of your account</span>
            <input
              type="email"
              name="email"
              autoComplete="email"
              value={email}
              onChange={(e) => setEmail(e.target.value)}
              disabled={busy}
              className={inputClass}
            />
          </label>
          <button type="submit" disabled={busy} className={primaryClass}>
            {busy ? 'Sending…' : 'Send the request'}
          </button>
        </>
      )}

      {step.kind === 'waiting' && (
        <div className="flex flex-col items-center gap-3 text-center" data-testid="device-request-waiting">
          <p className="text-sm text-muted-foreground">
            On your other device, approve the request only if it shows this number:
          </p>
          <p
            className="font-mono text-6xl font-bold tracking-widest"
            aria-label={`Number ${step.request.matchNumber}`}
          >
            {step.request.matchNumber}
          </p>
          <p className="text-sm text-muted-foreground" role="status">
            Waiting for approval…
          </p>
        </div>
      )}

      {step.kind === 'closed' && (
        <p className="text-sm" role="status">
          This request is over: it was declined, it expired, or no device could answer it. You
          can send a new one.
        </p>
      )}

      {step.kind === 'closed' && (
        <button type="button" className={primaryClass} onClick={() => setStep({ kind: 'email' })}>
          Send a new request
        </button>
      )}

      <button type="button" onClick={onBack} className={linkClass}>
        Back to sign in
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
  )
}
