import { useEffect, useId, useState } from 'react'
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
import { levelHasKey, sealValue } from '@/lib/crypto/protect'
import { unlockSession } from '@/lib/crypto/session'
import type { Envelope } from '@/lib/crypto/values'
import { type ProtectableType, parseTyped, protectionErrorText, toInput } from './protectionText'
import { GrantPasskeyLink } from './grantLink'

/**
 * The dialog is rendered inside a cell or a new row, and React events
 * bubble out of portals to those ancestors: Enter here must not commit
 * the new row before the value is sealed, nor a right-click open the
 * row's menu.
 */
export const stayInDialog = {
  onKeyDown: (e: React.SyntheticEvent) => e.stopPropagation(),
  onClick: (e: React.SyntheticEvent) => e.stopPropagation(),
  onPointerDown: (e: React.SyntheticEvent) => e.stopPropagation(),
  onContextMenu: (e: React.SyntheticEvent) => e.stopPropagation(),
}

export interface ProtectDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  /** The column's type: the value and the hint are typed like it. */
  type: ProtectableType
  /** The value already there (clear), to prefill. */
  initialValue?: unknown
  initialPreview?: string | number
  /** Set when the level is imposed (a protected column). */
  fixedLevel?: Level
  /** Default choice when the level is free. */
  defaultLevel?: Level
  /** A clear value is being replaced: say what happens to it. */
  replacesClearValue?: boolean
  /** Editing a protected value (the title says so; empty clears it). */
  editing?: boolean
  /** Receives the sealed value, or `null` when an edit emptied it. The
   *  clear value never reaches it. */
  onSealed: (envelope: Envelope | null) => Promise<void> | void
}

/**
 * access/enforce-encryption-tiers — "Protéger ce champ": the level
 * (Secret or YubiKey), the value and its clear hint. The value is
 * encrypted here, on this device, before anything is sent. The first
 * value of a level creates that level's key with the passkey that
 * answers, and the dialog says so beforehand.
 */
export function ProtectDialog({
  open,
  onOpenChange,
  type,
  initialValue,
  initialPreview,
  fixedLevel,
  defaultLevel = 'secret',
  replacesClearValue = false,
  editing = false,
  onSealed,
}: ProtectDialogProps) {
  const { t } = useTranslation(['protection', 'common'])
  const ids = useId()
  const yubikeyHere = unlockSession.canUnlock('yubikey')
  const [level, setLevel] = useState<Level>(fixedLevel ?? defaultLevel)
  const [value, setValue] = useState('')
  const [preview, setPreview] = useState('')
  const [firstKey, setFirstKey] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [failure, setFailure] = useState<unknown>(null)

  useEffect(() => {
    if (!open) return
    setLevel(fixedLevel ?? (defaultLevel === 'yubikey' && !yubikeyHere ? 'secret' : defaultLevel))
    setValue(toInput(type, initialValue))
    setPreview(toInput(type, initialPreview))
    setError(null)
    setFailure(null)
    setBusy(false)
  }, [open, fixedLevel, defaultLevel, type, initialValue, initialPreview, yubikeyHere])

  // Warn before the first value of a level turns a passkey into its key.
  useEffect(() => {
    if (!open || unlockSession.isUnlocked(level)) {
      setFirstKey(false)
      return
    }
    let live = true
    levelHasKey(level)
      .then((has) => live && setFirstKey(!has))
      .catch(() => live && setFirstKey(false))
    return () => {
      live = false
    }
  }, [open, level])

  const inputType = type === 'number' ? 'number' : type === 'date' ? 'date' : 'text'
  const levelBlocked = level === 'yubikey' && !yubikeyHere

  const submit = async (event: React.FormEvent) => {
    event.preventDefault()
    if (busy || levelBlocked) return
    const parsed = parseTyped(type, value)
    if (parsed === null && !editing) {
      setError(t('form.valueRequired'))
      return
    }
    setBusy(true)
    setError(null)
    setFailure(null)
    try {
      if (parsed === null) {
        await onSealed(null)
      } else {
        const hint = type === 'text' ? preview.trim() || undefined : (parseTyped(type, preview) ?? undefined)
        await onSealed(await sealValue(level, parsed, hint))
      }
      onOpenChange(false)
    } catch (err) {
      setError(protectionErrorText(err, t('value.saveFailed')))
      setFailure(err)
    } finally {
      setBusy(false)
    }
  }

  const choices: Level[] = fixedLevel ? [fixedLevel] : ['secret', 'yubikey']

  return (
    <Dialog open={open} onOpenChange={(next) => !busy && onOpenChange(next)}>
      <DialogContent>
        <form onSubmit={submit} className="flex flex-col gap-3" {...stayInDialog}>
          <DialogHeader>
            <DialogTitle>{editing ? t('form.editTitle') : t('form.protectTitle')}</DialogTitle>
            {replacesClearValue && <DialogDescription>{t('form.erasure')}</DialogDescription>}
          </DialogHeader>
          <fieldset className="flex flex-col gap-1.5">
            <legend className="mb-1 text-xs font-medium">{t('form.level')}</legend>
            {choices.map((choice) => {
              const disabled = choice === 'yubikey' && !yubikeyHere && !fixedLevel
              return (
                <label
                  key={choice}
                  className="flex items-start gap-2 rounded-md border border-border p-2 text-sm has-checked:border-primary has-disabled:opacity-60"
                >
                  <input
                    type="radio"
                    name={`${ids}-level`}
                    value={choice}
                    checked={level === choice}
                    disabled={disabled || !!fixedLevel}
                    onChange={() => setLevel(choice)}
                    className="mt-1"
                  />
                  <span className="flex flex-col">
                    <span className="font-medium">{t(`level.${choice}`)}</span>
                    <span className="text-xs text-muted-foreground">
                      {choice === 'yubikey' && !yubikeyHere ? t('level.yubikeyNeedsApp') : t(`level.${choice}Hint`)}
                    </span>
                  </span>
                </label>
              )
            })}
          </fieldset>
          <label className="flex flex-col gap-1 text-xs">
            <span className="font-medium">{t('form.value')}</span>
            <input
              type={inputType}
              step={type === 'number' ? 'any' : undefined}
              value={value}
              onChange={(e) => {
                setValue(e.target.value)
                if (error) setError(null)
              }}
              autoComplete="off"
              spellCheck={false}
              className="rounded border border-input bg-background px-2 py-1 text-sm pointer-coarse:min-h-11 focus:outline-none focus:ring-1 focus:ring-ring"
            />
          </label>
          <div className="flex flex-col gap-1 text-xs">
          <label className="flex flex-col gap-1">
            <span className="font-medium">{t('form.preview')}</span>
            <input
              type={inputType}
              step={type === 'number' ? 'any' : undefined}
              value={preview}
              onChange={(e) => setPreview(e.target.value)}
              placeholder={type === 'text' ? t('form.previewPlaceholder') : undefined}
              maxLength={type === 'text' ? 200 : undefined}
              autoComplete="off"
              aria-describedby={`${ids}-preview-help`}
              className="rounded border border-input bg-background px-2 py-1 text-sm pointer-coarse:min-h-11 focus:outline-none focus:ring-1 focus:ring-ring"
            />
          </label>
            <span id={`${ids}-preview-help`} className="text-[11px] text-muted-foreground">
              {t('form.previewHelp')}
            </span>
          </div>
          {firstKey && <p className="text-xs text-amber-700 dark:text-amber-400">{t('form.firstKey')}</p>}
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
            <Button type="submit" disabled={busy || levelBlocked}>
              {busy ? t('form.working') : editing ? t('form.save') : t('form.submit')}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
