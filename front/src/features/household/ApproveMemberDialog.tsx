import { useState } from 'react'
import { useTranslation } from 'react-i18next'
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
  approveHouseholdInvitation,
  denyHouseholdInvitation,
  stepUpOptions,
  type HouseholdInvitation,
} from '@/lib/api'
import { apiErrorMessage } from '@/lib/errorMessages'
import { passkeyErrorMessage } from '@/lib/passkeyErrors'
import { getPasskey } from '@/lib/webauthn'

/** Digits the person's device shows (access/type-approval-number). */
const NUMBER_PATTERN = /^\d{4}$/

/**
 * access/manage-household — letting an invited person in. Same gesture
 * as approving a new device (features/devices/DeviceRequestPrompt): this
 * screen never sees the number, the administrator types the one the
 * person's device shows, then passes a fresh passkey check. Three wrong
 * numbers close the request.
 */
export function ApproveMemberDialog({
  invitation,
  onClose,
}: {
  invitation: HouseholdInvitation
  onClose: () => void
}) {
  const { t } = useTranslation('household')
  const [number, setNumber] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const gone = (e: unknown) => e instanceof ApiError && e.status === 404

  const approve = async () => {
    if (!NUMBER_PATTERN.test(number)) return
    setBusy(true)
    setError(null)
    try {
      const check = await stepUpOptions('approve_member', invitation.id, Number(number))
      const stepUp = { ceremonyId: check.ceremonyId, credential: await getPasskey(check.options) }
      await approveHouseholdInvitation(invitation.id, stepUp)
      toast.success(t('approve.approved', { name: invitation.name }))
      onClose()
    } catch (e) {
      if (gone(e)) {
        toast.error(t('approve.gone'))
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
      setError(apiErrorMessage(e, 'household') ?? passkeyErrorMessage(e, t('approve.failed')))
    } finally {
      setBusy(false)
    }
  }

  const deny = async () => {
    setBusy(true)
    try {
      await denyHouseholdInvitation(invitation.id)
      toast.success(t('approve.denied'))
    } catch (e) {
      if (!gone(e)) toast.error(apiErrorMessage(e, 'household') ?? t('approve.denyFailed'))
    } finally {
      setBusy(false)
      onClose()
    }
  }

  return (
    <Dialog open onOpenChange={(next) => !next && !busy && onClose()}>
      <DialogContent className="sm:max-w-lg" data-testid="approve-member-dialog">
        <DialogHeader>
          <DialogTitle>{t('approve.title', { name: invitation.name })}</DialogTitle>
          <DialogDescription>
            {t('approve.description', {
              name: invitation.name,
              email: invitation.email,
              description: invitation.description ?? '',
            })}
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
            <span className="font-medium">{t('approve.numberLabel')}</span>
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
            <span className="text-sm text-muted-foreground">{t('approve.hint')}</span>
          </label>
          {error && (
            <p role="alert" className="text-destructive">
              {error}
            </p>
          )}
          <div className="flex justify-end gap-2">
            <Button type="button" variant="ghost" size="sm" onClick={() => void deny()} disabled={busy}>
              {t('approve.deny')}
            </Button>
            <Button type="submit" size="sm" disabled={!NUMBER_PATTERN.test(number) || busy}>
              {busy ? t('approve.waiting') : t('approve.submit')}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  )
}
