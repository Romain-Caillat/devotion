import { useEffect, useState } from 'react'
import { toast } from 'sonner'
import { useTranslation } from 'react-i18next'
import { setPropertyProtection } from '@/lib/api'
import type { Level } from '@/lib/crypto/keys'
import { unlockSession } from '@/lib/crypto/session'
import type { Block } from '@/lib/types'
import { lowerProtectionProof } from './makeOrdinary'
import { type BulkPreview, OtherLevelError, protectColumn } from './protectColumn'
import { type ProtectableType, isProtectableType, levelLabel, protectionErrorText } from './protectionText'
import { GrantPasskeyLink } from './grantLink'

type Choice = Level | 'ordinary'

export interface ColumnProtectionFieldProps {
  type: string
  /** Create mode: the choice is applied by the caller after creation. */
  value?: Level | null
  onChange?: (level: Level | null) => void
  /** Edit mode: the column as it is, applied here on confirmation. */
  existing?: {
    collectionId: string
    name: string
    protection?: Level
    onUpdated: (block: Block) => void
  }
}

/**
 * access/enforce-encryption-tiers — the "Protection" section of the
 * property editor: Ordinaire, Secret or YubiKey. On an existing column,
 * raising it is its own confirmed step (never the editor's Save): every
 * clear value is encrypted on this device, the warning about history,
 * trash and backups is shown first, and progress is counted. The
 * confirmation sits inline, inside the editor's popover, so no second
 * layer can close the first mid-way.
 */
export function ColumnProtectionField({ type, value, onChange, existing }: ColumnProtectionFieldProps) {
  const { t } = useTranslation(['protection', 'common'])
  const current: Choice = existing ? (existing.protection ?? 'ordinary') : (value ?? 'ordinary')
  const [choice, setChoice] = useState<Choice>(current)
  const [confirming, setConfirming] = useState(false)
  const [preview, setPreview] = useState<BulkPreview>('none')
  const [progress, setProgress] = useState<{ done: number; total: number } | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [failure, setFailure] = useState<unknown>(null)
  useEffect(() => setChoice(current), [current])

  if (!isProtectableType(type)) {
    return <p className="text-[11px] text-muted-foreground">{t('column.notProtectable')}</p>
  }
  const ptype: ProtectableType = type
  const yubikeyHere = unlockSession.canUnlock('yubikey')

  const pick = (next: Choice) => {
    setChoice(next)
    setConfirming(false)
    setError(null)
    if (!existing) onChange?.(next === 'ordinary' ? null : next)
  }

  const apply = async () => {
    if (!existing || busy) return
    setBusy(true)
    setError(null)
    setFailure(null)
    try {
      let updated: Block
      if (choice === 'ordinary') {
        // Lowering takes a fresh passkey gesture (the YubiKey's for a
        // YubiKey column): a session alone never lowers a column.
        const stepUp = existing.protection ? await lowerProtectionProof(existing.protection) : undefined
        updated = await setPropertyProtection(existing.collectionId, existing.name, null, stepUp)
        toast.success(t('column.lowered', { name: existing.name }))
      } else {
        updated = await protectColumn(existing.collectionId, { name: existing.name, type: ptype }, choice, {
          preview,
          onProgress: (done, total) => setProgress({ done, total }),
          ...(existing.protection === 'yubikey' && choice === 'secret' ? { lowerFrom: 'yubikey' as const } : {}),
        })
        toast.success(t('column.done', { name: existing.name }))
      }
      setConfirming(false)
      existing.onUpdated(updated)
    } catch (err) {
      setError(err instanceof OtherLevelError ? t('column.otherLevel') : protectionErrorText(err, t('column.failed')))
      setFailure(err)
    } finally {
      setBusy(false)
      setProgress(null)
    }
  }

  const changed = existing !== undefined && choice !== current
  const raising = choice !== 'ordinary'

  return (
    <fieldset className="flex flex-col gap-1.5 border-t border-border pt-2 text-xs">
      <legend className="sr-only">{t('column.section')}</legend>
      <span className="font-medium text-foreground">{t('column.section')}</span>
      <div role="radiogroup" aria-label={t('column.section')} className="flex gap-1">
        {(['ordinary', 'secret', 'yubikey'] as const).map((c) => {
          const disabled = busy || (c === 'yubikey' && !yubikeyHere)
          return (
            <label
              key={c}
              className="flex flex-1 items-center justify-center gap-1 rounded border border-input px-2 py-1 pointer-coarse:min-h-11 has-checked:border-primary has-checked:bg-primary/10 has-disabled:opacity-50"
            >
              <input
                type="radio"
                name="column-protection"
                value={c}
                checked={choice === c}
                disabled={disabled}
                onChange={() => pick(c)}
                className="sr-only"
              />
              {c === 'ordinary' ? t('level.ordinary') : levelLabel(c)}
            </label>
          )
        })}
      </div>
      <p className="text-[11px] text-muted-foreground">
        {choice === 'ordinary' ? t('level.ordinaryHint') : t(`level.${choice}Hint`)}
      </p>
      {choice !== 'ordinary' && <p className="text-[11px] text-muted-foreground">{t('column.help')}</p>}
      {!yubikeyHere && <p className="text-[11px] text-muted-foreground">{t('level.yubikeyNeedsApp')}</p>}
      {changed && !confirming && (
        <button
          type="button"
          onClick={() => setConfirming(true)}
          className="self-end rounded border border-input px-2 py-1 font-medium pointer-coarse:min-h-11 hover:bg-muted"
        >
          {t('column.apply')}
        </button>
      )}
      {changed && confirming && existing && (
        <div role="group" aria-label={raising ? t('column.confirmTitle', { name: existing.name }) : t('column.lowerTitle', { name: existing.name })} className="flex flex-col gap-1.5 rounded border border-amber-500/40 bg-amber-500/5 p-2">
          <p className="font-medium">
            {raising ? t('column.confirmTitle', { name: existing.name }) : t('column.lowerTitle', { name: existing.name })}
          </p>
          <p>{raising ? t('column.confirmBody') : t('column.lowerBody')}</p>
          {raising && <p>{t('form.erasure')}</p>}
          {raising && ptype === 'text' && (
            <label className="flex items-center gap-1.5">
              <input
                type="checkbox"
                checked={preview === 'last4'}
                onChange={(e) => setPreview(e.target.checked ? 'last4' : 'none')}
                disabled={busy}
              />
              {t('column.previewLast4')}
            </label>
          )}
          {progress && (
            <p role="status">{t('column.progress', { done: progress.done, total: progress.total })}</p>
          )}
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setConfirming(false)}
              disabled={busy}
              className="rounded px-2 py-1 text-muted-foreground pointer-coarse:min-h-11 hover:bg-muted"
            >
              {t('common:actions.cancel')}
            </button>
            <button
              type="button"
              onClick={() => void apply()}
              disabled={busy}
              className="rounded bg-primary px-2 py-1 font-medium text-primary-foreground pointer-coarse:min-h-11 hover:bg-primary/90 disabled:opacity-50"
            >
              {busy ? t('form.working') : raising ? t('column.confirm') : t('column.confirmLower')}
            </button>
          </div>
        </div>
      )}
      {error && (
        <p role="alert" className="text-[11px] text-destructive">
          {error}
        </p>
      )}
      <GrantPasskeyLink error={failure} />
    </fieldset>
  )
}
