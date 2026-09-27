import { useCallback, useEffect, useState } from 'react'
import { toast } from 'sonner'
import { useTranslation } from 'react-i18next'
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
  const { t } = useTranslation('devices')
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
      toast.success(t('request.approved', { name: name.trim() }))
      onClose()
    } catch (e) {
      if (gone(e)) {
        toast.error(t('request.gone'))
        onClose()
        return
      }
      if (e instanceof ApiError && e.code === 'APPROVAL_NUMBER_EXHAUSTED') {
        toast.error(t('errors.APPROVAL_NUMBER_EXHAUSTED'))
        onClose()
        return
      }
      if (e instanceof ApiError && e.code === 'WRONG_APPROVAL_NUMBER') {
        setNumber('')
        setError(t('errors.WRONG_APPROVAL_NUMBER'))
        return
      }
      setError(passkeyErrorMessage(e, t('request.approveFailed')))
    } finally {
      setBusy(false)
    }
  }

  const deny = async () => {
    setBusy(true)
    try {
      await denyDeviceRequest(request.id)
      toast.success(t('request.declined'))
    } catch (e) {
      if (!gone(e)) toast.error(passkeyErrorMessage(e, t('request.declineFailed')))
    } finally {
      setBusy(false)
      onClose()
    }
  }

  return (
    <Dialog open onOpenChange={(next) => !next && !busy && onClose()}>
      <DialogContent className="sm:max-w-lg" data-testid="device-request-prompt">
        <DialogHeader>
          <DialogTitle>{t('request.title')}</DialogTitle>
          <DialogDescription>
            {t('request.asking', { description: request.description })}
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
            <span className="font-medium">{t('request.numberLabel')}</span>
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
              {t('request.numberHint')}
            </span>
          </label>
          <label className="flex flex-col gap-1">
            <span className="font-medium">{t('add.nameLabel')}</span>
            <Input value={name} onChange={(e) => setName(e.target.value)} maxLength={80} />
          </label>
          <fieldset className="flex flex-col gap-1">
            <legend className="mb-1 font-medium">{t('kind.legend')}</legend>
            <label className="flex items-start gap-2">
              <input
                type="radio"
                name="request-kind"
                checked={kind === 'trusted'}
                onChange={() => setKind('trusted')}
                className="mt-1"
              />
              <span>
                {t('kind.trusted')}{' '}
                <span className="text-muted-foreground">{t('kind.trustedHint')}</span>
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
                {t('kind.restricted')}{' '}
                <span className="text-muted-foreground">{t('kind.restrictedHint')}</span>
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
              {t('request.decline')}
            </Button>
            <Button type="submit" size="sm" disabled={!canApprove || busy}>
              {busy ? t('request.waitingForPasskey') : t('request.approve')}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  )
}
