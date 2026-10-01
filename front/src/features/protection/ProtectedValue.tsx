import { useEffect, useRef, useState } from 'react'
import { Copy, Eye, EyeOff, Lock, Pencil } from 'lucide-react'
import { toast } from 'sonner'
import { useTranslation } from 'react-i18next'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { copySecret } from '@/lib/crypto/clipboard'
import type { Level } from '@/lib/crypto/keys'
import { openValue } from '@/lib/crypto/protect'
import { unlockSession } from '@/lib/crypto/session'
import { useLevelUnlocked } from '@/lib/crypto/useUnlockSession'
import { type Envelope, isEnvelope, isRedacted } from '@/lib/crypto/values'
import { ProtectDialog } from './ProtectDialog'
import { toastProtectionError } from './grantLink'
import {
  type ProtectableType,
  copyText,
  formatClear,
  levelLabel,
  protectionErrorText,
} from './protectionText'

/** Shown in place of a protected value without a hint. */
const MASK = '••••••••'

export interface ProtectedValueProps {
  type: ProtectableType
  /** The column's own level, when the column is protected. */
  columnLevel?: Level
  /** The stored cell: an envelope, a redacted value, or empty. */
  value: unknown
  onCommit: (next: unknown) => void
  ariaLabel: string
  /** Kanban and gallery cards: the masked hint only. */
  compact?: boolean
}

/**
 * access/enforce-encryption-tiers — a protected cell. Masked by default
 * with its clear hint ("🔒 FR76 •••• 4521"); "Afficher" and "Copier" ask
 * for the passkey when the level is locked. A shown value goes back to
 * its mask as soon as the level locks (15 minutes for Secret, a few
 * minutes after use for YubiKey, the screen going to sleep, "Verrouiller
 * maintenant"). In the browser a YubiKey value offers "Ouvrir dans
 * l'application" instead: it never opens there.
 */
export function ProtectedValue({ type, columnLevel, value, onCommit, ariaLabel, compact }: ProtectedValueProps) {
  const { t } = useTranslation(['protection', 'common'])
  const envelope = isEnvelope(value) ? value : null
  const redacted = isRedacted(value) ? value : null
  const level: Level = envelope?.level ?? redacted?.level ?? columnLevel ?? 'secret'
  const unlocked = useLevelUnlocked(level)
  const [shown, setShown] = useState<{ for: Envelope; clear: unknown } | null>(null)
  const [editing, setEditing] = useState<{ clear: unknown } | null>(null)
  const [busy, setBusy] = useState(false)
  const mounted = useRef(true)
  useEffect(() => {
    mounted.current = true
    return () => {
      mounted.current = false
    }
  }, [])

  // The level locked: whatever was shown goes back behind its mask.
  useEffect(() => {
    if (!unlocked) setShown(null)
  }, [unlocked])

  const preview = envelope?.preview ?? redacted?.preview
  const masked = preview !== undefined && preview !== '' ? formatClear(type, preview) : MASK
  const visible = shown && shown.for === envelope ? formatClear(type, shown.clear) : null
  const labelled = t('value.protectedAriaLabel', { label: ariaLabel, level: levelLabel(level) })

  if (compact || redacted) {
    return (
      <span aria-label={labelled} className="inline-flex items-center gap-1 text-muted-foreground">
        <Lock size={11} aria-hidden="true" />
        {masked}
      </span>
    )
  }

  if (level === 'yubikey' && !unlockSession.canUnlock('yubikey')) {
    return (
      <span className="flex items-center gap-1.5 px-2 py-1 text-sm">
        <Lock size={12} aria-hidden="true" className="text-muted-foreground" />
        <span aria-label={labelled}>{envelope ? masked : ''}</span>
        <Popover>
          <PopoverTrigger className="rounded px-1.5 py-0.5 text-xs text-primary underline-offset-2 hover:underline pointer-coarse:min-h-11">
            {t('value.openInApp')}
          </PopoverTrigger>
          <PopoverContent className="w-72 text-xs">{t('value.openInAppDetail')}</PopoverContent>
        </Popover>
      </span>
    )
  }

  const run = async (action: () => Promise<void>) => {
    if (busy) return
    setBusy(true)
    try {
      await action()
    } catch (err) {
      toastProtectionError(err, protectionErrorText(err, t('value.openFailed')))
    } finally {
      if (mounted.current) setBusy(false)
    }
  }

  const show = () =>
    run(async () => {
      if (!envelope) return
      const clear = await openValue(envelope)
      if (mounted.current) setShown({ for: envelope, clear })
    })

  const copy = () =>
    run(async () => {
      if (!envelope) return
      const wasLocked = !unlockSession.isUnlocked(envelope.level)
      const clear = await openValue(envelope)
      try {
        await copySecret(copyText(type, clear))
        toast.success(t('value.copied'))
      } catch {
        // A passkey prompt can use up the click that allowed the copy
        // (Safari). The level is open now: one more click copies.
        if (wasLocked) toast.message(t('value.copyAgain'))
        else throw new Error('clipboard refused')
      }
    })

  const edit = () =>
    run(async () => {
      const clear = envelope ? await openValue(envelope) : null
      if (mounted.current) setEditing({ clear })
    })

  const buttonClass =
    'inline-flex size-7 shrink-0 items-center justify-center rounded text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-1 focus:ring-ring disabled:opacity-50 pointer-coarse:size-11'

  return (
    // Enter on these buttons must not also commit an enclosing new row.
    <span
      className="flex min-w-0 items-center gap-1 px-2 py-0.5 text-sm"
      onKeyDown={(e) => {
        if (e.key === 'Enter' || e.key === ' ') e.stopPropagation()
      }}
    >
      {envelope ? (
        <>
          <Lock size={12} aria-hidden="true" className="shrink-0 text-muted-foreground" />
          <span aria-label={labelled} className={visible ? 'min-w-0 truncate' : 'min-w-0 truncate text-muted-foreground'}>
            {visible ?? masked}
          </span>
          <button
            type="button"
            className={buttonClass}
            disabled={busy}
            onClick={() => (visible ? setShown(null) : void show())}
            aria-label={visible ? t('value.hideAriaLabel', { label: ariaLabel }) : t('value.showAriaLabel', { label: ariaLabel })}
            title={visible ? t('value.hide') : t('value.show')}
          >
            {visible ? <EyeOff size={14} aria-hidden="true" /> : <Eye size={14} aria-hidden="true" />}
          </button>
          <button
            type="button"
            className={buttonClass}
            disabled={busy}
            onClick={() => void copy()}
            aria-label={t('value.copyAriaLabel', { label: ariaLabel })}
            title={t('common:actions.copy')}
          >
            <Copy size={14} aria-hidden="true" />
          </button>
          <button
            type="button"
            className={buttonClass}
            disabled={busy}
            onClick={() => void edit()}
            aria-label={t('value.editAriaLabel', { label: ariaLabel })}
            title={t('value.edit')}
          >
            <Pencil size={13} aria-hidden="true" />
          </button>
        </>
      ) : (
        <button
          type="button"
          className="flex items-center gap-1 rounded px-1 py-0.5 text-xs text-muted-foreground hover:bg-muted pointer-coarse:min-h-11"
          onClick={() => setEditing({ clear: null })}
          aria-label={t('value.editAriaLabel', { label: ariaLabel })}
        >
          <Lock size={11} aria-hidden="true" />
          {t('value.empty')}
        </button>
      )}
      <ProtectDialog
        open={editing !== null}
        onOpenChange={(open) => !open && setEditing(null)}
        type={type}
        initialValue={editing?.clear}
        initialPreview={envelope?.preview}
        fixedLevel={columnLevel ?? envelope?.level}
        editing={envelope !== null}
        onSealed={(sealed) => onCommit(sealed)}
      />
    </span>
  )
}
