import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import type { Level } from '@/lib/crypto/keys'
import { openValue } from '@/lib/crypto/protect'
import { unlockSession } from '@/lib/crypto/session'
import type { Envelope } from '@/lib/crypto/values'
import type { Block } from '@/lib/types'
import { GrantPasskeyLink } from './grantLink'
import { makeColumnOrdinary } from './makeOrdinary'
import { protectionErrorText } from './protectionText'
import { stayInDialog } from './ProtectDialog'

export interface MakeOrdinaryDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  /** The protected value of this field (`null` for an empty cell). */
  envelope: Envelope | null
  /** Set when the column itself is protected: the whole column turns
   *  ordinary, every value decrypted on this device. */
  column?: { collectionId: string; name: string; level: Level }
  /** One value: receives it decrypted, to write back readable. */
  onClear: (value: unknown) => Promise<void> | void
  /** The whole column: the collection as lowered, and the entries
   *  written back. */
  onColumnDone?: (result: { collection: Block | null; entries: Block[] }) => void
  /** Throws when the result cannot reach the server now (offline): run
   *  before any gesture, so nothing is decrypted for nothing. */
  assertWritable?: () => void
}

/**
 * access/enforce-encryption-tiers — "Rendre ordinaire…": unlock (the
 * passkey, or a YubiKey in the installed app), decrypt on this device,
 * write the value back readable. Says first that the server, search
 * and the assistant read it again. In a protected column the same
 * gesture makes the whole column ordinary.
 */
export function MakeOrdinaryDialog({
  open,
  onOpenChange,
  envelope,
  column,
  onClear,
  onColumnDone,
  assertWritable,
}: MakeOrdinaryDialogProps) {
  const { t } = useTranslation(['protection', 'common'])
  const [busy, setBusy] = useState(false)
  const [progress, setProgress] = useState<{ done: number; total: number } | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [failure, setFailure] = useState<unknown>(null)

  useEffect(() => {
    if (!open) return
    setBusy(false)
    setProgress(null)
    setError(null)
    setFailure(null)
  }, [open])

  const level = column?.level ?? envelope?.level ?? 'secret'
  const blocked = !unlockSession.canUnlock(level)

  const submit = async (event: React.FormEvent) => {
    event.preventDefault()
    if (busy || blocked) return
    setBusy(true)
    setError(null)
    setFailure(null)
    try {
      assertWritable?.()
      if (column) {
        const result = await makeColumnOrdinary(
          column.collectionId,
          { name: column.name, protection: column.level },
          { onProgress: (done, total) => setProgress({ done, total }) },
        )
        onColumnDone?.(result)
      } else if (envelope) {
        await onClear(await openValue(envelope))
      }
      onOpenChange(false)
    } catch (err) {
      setError(protectionErrorText(err, column ? t('ordinary.columnFailed') : t('ordinary.failed')))
      setFailure(err)
    } finally {
      setBusy(false)
      setProgress(null)
    }
  }

  return (
    <Dialog open={open} onOpenChange={(next) => !busy && onOpenChange(next)}>
      <DialogContent>
        <form onSubmit={submit} className="flex flex-col gap-3" {...stayInDialog}>
          <DialogHeader>
            <DialogTitle>{column ? t('ordinary.columnTitle', { name: column.name }) : t('ordinary.title')}</DialogTitle>
            <DialogDescription>{column ? t('ordinary.columnBody') : t('ordinary.body')}</DialogDescription>
          </DialogHeader>
          <p className="text-xs text-amber-700 dark:text-amber-400">{t('ordinary.readable')}</p>
          {blocked && <p className="text-xs text-muted-foreground">{t('level.yubikeyNeedsApp')}</p>}
          {progress && (
            <p role="status" className="text-xs">
              {t('ordinary.progress', { done: progress.done, total: progress.total })}
            </p>
          )}
          {error && (
            <p role="alert" className="text-xs text-destructive">
              {error}
            </p>
          )}
          <GrantPasskeyLink error={failure} />
          <DialogFooter>
            <Button type="button" variant="ghost" onClick={() => onOpenChange(false)} disabled={busy}>
              {t('common:actions.cancel')}
            </Button>
            <Button type="submit" disabled={busy || blocked}>
              {busy ? t('ordinary.working') : column ? t('ordinary.columnSubmit') : t('ordinary.submit')}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
