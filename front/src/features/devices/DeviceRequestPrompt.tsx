import { useCallback, useEffect, useState } from 'react'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import {
  ApiError,
  approveDeviceRequest,
  denyDeviceRequest,
  listDeviceRequests,
  stepUpOptions,
  type DeviceKind,
  type PendingDeviceRequest,
} from '@/lib/api'
import { passkeyErrorMessage } from '@/lib/passkeyErrors'
import type { Block } from '@/lib/types'
import { getPasskey } from '@/lib/webauthn'
import { DeviceScopeFields, EMPTY_SCOPE, scopeInput, scopeIsSet, type DeviceScope } from './DeviceScopeFields'

/** How often a trusted device looks for new sign-in requests. */
export const REQUESTS_POLL_MS = 5000

/** Digits the new device shows (access/type-approval-number). */
const NUMBER_PATTERN = /^\d{4}$/

/**
 * access/sign-in-without-password — on a trusted, signed-in device:
 * watches for sign-in requests from new devices of this account and
 * asks. This device never sees the number: the owner types the one the
 * new device shows (a stranger's request shows it only to the
 * stranger), then passes a fresh passkey check and makes an explicit
 * choice, trusted or restricted. Three wrong numbers close the request.
 * Closing without deciding hides that request on this device; it
 * expires on its own.
 */
export function DeviceRequestPrompt({ pages }: { pages: Block[] }) {
  const [requests, setRequests] = useState<PendingDeviceRequest[]>([])
  const [dismissed, setDismissed] = useState<Set<string>>(new Set())

  const refresh = useCallback(() => {
    listDeviceRequests()
      // An expired request can no longer be approved: never ask.
      .then((list) => setRequests(list.filter((r) => Date.parse(r.expiresAt) > Date.now())))
      .catch(() => {
        // Offline or not allowed here: nothing to ask about.
      })
  }, [])

  useEffect(() => {
    refresh()
    const timer = setInterval(() => {
      if (typeof document === 'undefined' || document.visibilityState !== 'hidden') refresh()
    }, REQUESTS_POLL_MS)
    const onVisible = () => {
      if (document.visibilityState === 'visible') refresh()
    }
    document.addEventListener('visibilitychange', onVisible)
    return () => {
      clearInterval(timer)
      document.removeEventListener('visibilitychange', onVisible)
    }
  }, [refresh])

  const current = requests.find((r) => !dismissed.has(r.id))
  if (!current) return null

  const done = (id: string) => {
    setDismissed((prev) => new Set(prev).add(id))
    refresh()
  }

  return (
    <RequestDialog
      key={current.id}
      request={current}
      pages={pages}
      onClose={() => done(current.id)}
    />
  )
}

function RequestDialog({
  request,
  pages,
  onClose,
}: {
  request: PendingDeviceRequest
  pages: Block[]
  onClose: () => void
}) {
  const [number, setNumber] = useState('')
  const [name, setName] = useState(request.description)
  const [kind, setKind] = useState<DeviceKind | null>(null)
  const [scope, setScope] = useState<DeviceScope>(EMPTY_SCOPE)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const restricted = kind === 'restricted'
  const canApprove =
    NUMBER_PATTERN.test(number) &&
    kind !== null &&
    name.trim().length > 0 &&
    (!restricted || scopeIsSet(scope))

  const gone = (e: unknown) => e instanceof ApiError && e.status === 404

  const approve = async () => {
    if (!canApprove || kind === null) return
    setBusy(true)
    setError(null)
    try {
      const check = await stepUpOptions('approve', request.id, Number(number))
      const stepUp = { ceremonyId: check.ceremonyId, credential: await getPasskey(check.options) }
      await approveDeviceRequest(request.id, {
        stepUp,
        name: name.trim(),
        kind,
        ...(restricted ? scopeInput(scope) : {}),
      })
      toast.success(`${name.trim()} can now sign in`)
      onClose()
    } catch (e) {
      if (gone(e)) {
        toast.error('This request is no longer waiting.')
        onClose()
        return
      }
      if (e instanceof ApiError && e.code === 'APPROVAL_NUMBER_EXHAUSTED') {
        toast.error('Three wrong numbers: the request is closed. The new device can send a new one.')
        onClose()
        return
      }
      if (e instanceof ApiError && e.code === 'WRONG_APPROVAL_NUMBER') {
        setNumber('')
        setError('That is not the number shown on the new device. Check it and type it again.')
        return
      }
      setError(passkeyErrorMessage(e, 'Could not approve the request'))
    } finally {
      setBusy(false)
    }
  }

  const deny = async () => {
    setBusy(true)
    try {
      await denyDeviceRequest(request.id)
      toast.success('Request declined')
    } catch (e) {
      if (!gone(e)) toast.error(passkeyErrorMessage(e, 'Could not decline the request'))
    } finally {
      setBusy(false)
      onClose()
    }
  }

  return (
    <Dialog open onOpenChange={(next) => !next && !busy && onClose()}>
      <DialogContent className="sm:max-w-lg" data-testid="device-request-prompt">
        <DialogHeader>
          <DialogTitle>Let a new device in?</DialogTitle>
          <DialogDescription>
            {request.description} is asking to sign in to your account.
          </DialogDescription>
        </DialogHeader>
        <form
          className="flex flex-col gap-3"
          onSubmit={(e) => {
            e.preventDefault()
            void approve()
          }}
        >
          <label className="flex flex-col items-center gap-1 text-center">
            <span className="font-medium">Number shown on the new device</span>
            <Input
              value={number}
              onChange={(e) => setNumber(e.target.value.replace(/\D/g, '').slice(0, 4))}
              inputMode="numeric"
              autoComplete="off"
              autoFocus
              maxLength={4}
              placeholder="0000"
              className="h-14 w-40 text-center font-mono text-3xl tracking-widest"
            />
            <span className="text-sm text-muted-foreground">
              If you did not just ask to sign in on another device, decline.
            </span>
          </label>
          <label className="flex flex-col gap-1">
            <span className="font-medium">Name</span>
            <Input value={name} onChange={(e) => setName(e.target.value)} maxLength={80} />
          </label>
          <fieldset className="flex flex-col gap-1">
            <legend className="mb-1 font-medium">Type</legend>
            <label className="flex items-start gap-2">
              <input
                type="radio"
                name="request-kind"
                checked={kind === 'trusted'}
                onChange={() => setKind('trusted')}
                className="mt-1"
              />
              <span>
                Trusted{' '}
                <span className="text-muted-foreground">— your own phone or computer; signs in as you</span>
              </span>
            </label>
            <label className="flex items-start gap-2">
              <input
                type="radio"
                name="request-kind"
                checked={restricted}
                onChange={() => setKind('restricted')}
                className="mt-1"
              />
              <span>
                Restricted{' '}
                <span className="text-muted-foreground">— a wall display or shared tablet; sees only what you pick</span>
              </span>
            </label>
          </fieldset>
          {restricted && <DeviceScopeFields pages={pages} value={scope} onChange={setScope} />}
          {error && (
            <p role="alert" className="text-destructive">
              {error}
            </p>
          )}
          <div className="flex justify-end gap-2">
            <Button type="button" variant="ghost" size="sm" onClick={() => void deny()} disabled={busy}>
              Decline
            </Button>
            <Button type="submit" size="sm" disabled={!canApprove || busy}>
              {busy ? 'Waiting for your passkey…' : 'Approve with a passkey'}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  )
}
