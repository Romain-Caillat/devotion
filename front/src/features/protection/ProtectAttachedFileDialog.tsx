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
import { levelHasKey } from '@/lib/crypto/protect'
import { unlockSession } from '@/lib/crypto/session'
import { type ProtectedFileNode, protectAttachedFile } from './fileProtection'
import { GrantPasskeyLink } from './grantLink'
import { protectionErrorText } from './protectionText'
import { stayInDialog } from './ProtectDialog'

export interface ProtectAttachedFileDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  /** The page whose body holds the file. */
  pageId: string
  /** The file node as it is in the page (readable upload). */
  node: { url: string; name?: unknown } | null
  /** Receives the protected node now in the page. */
  onProtected: (node: ProtectedFileNode) => void
}

/**
 * access/enforce-encryption-tiers — "Protéger ce fichier…" on a file
 * already attached in clear: the level and the clear hint, then the
 * file is downloaded, encrypted on this device and sent back encrypted
 * in its place; the server erases the readable copy (history, trash, a
 * document capture's original). The dialog says that backups already
 * made keep it until they expire.
 */
export function ProtectAttachedFileDialog({ open, onOpenChange, pageId, node, onProtected }: ProtectAttachedFileDialogProps) {
  const { t } = useTranslation(['protection', 'common'])
  const ids = useId()
  const yubikeyHere = unlockSession.canUnlock('yubikey')
  const [level, setLevel] = useState<Level>('secret')
  const [preview, setPreview] = useState('')
  const [firstKey, setFirstKey] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [failure, setFailure] = useState<unknown>(null)

  useEffect(() => {
    if (!open) return
    setLevel('secret')
    setPreview('')
    setBusy(false)
    setError(null)
    setFailure(null)
  }, [open])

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

  const submit = async (event: React.FormEvent) => {
    event.preventDefault()
    if (!node || busy) return
    setBusy(true)
    setError(null)
    setFailure(null)
    try {
      onProtected(await protectAttachedFile(pageId, node, level, preview.trim() || undefined))
      onOpenChange(false)
    } catch (err) {
      setError(protectionErrorText(err, t('file.attachedFailed')))
      setFailure(err)
    } finally {
      setBusy(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={(next) => !busy && onOpenChange(next)}>
      <DialogContent>
        <form onSubmit={submit} className="flex flex-col gap-3" {...stayInDialog}>
          <DialogHeader>
            <DialogTitle>{t('file.attachedTitle')}</DialogTitle>
            <DialogDescription>{t('file.attachedBody')}</DialogDescription>
          </DialogHeader>
          <fieldset className="flex flex-col gap-1.5">
            <legend className="mb-1 text-xs font-medium">{t('form.level')}</legend>
            {(['secret', 'yubikey'] as const).map((choice) => (
              <label
                key={choice}
                className="flex items-start gap-2 rounded-md border border-border p-2 text-sm has-checked:border-primary has-disabled:opacity-60"
              >
                <input
                  type="radio"
                  name={`${ids}-level`}
                  checked={level === choice}
                  disabled={busy || (choice === 'yubikey' && !yubikeyHere)}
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
            ))}
          </fieldset>
          <div className="flex flex-col gap-1 text-xs">
            <label className="flex flex-col gap-1">
              <span className="font-medium">{t('form.preview')}</span>
              <input
                type="text"
                value={preview}
                onChange={(e) => setPreview(e.target.value)}
                maxLength={200}
                autoComplete="off"
                disabled={busy}
                aria-describedby={`${ids}-preview-help`}
                className="rounded border border-input bg-background px-2 py-1 text-sm pointer-coarse:min-h-11 focus:outline-none focus:ring-1 focus:ring-ring"
              />
            </label>
            <span id={`${ids}-preview-help`} className="text-[11px] text-muted-foreground">
              {t('file.attachedPreviewHelp')}
            </span>
          </div>
          <p className="text-xs">{t('file.attachedErasure')}</p>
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
            <Button type="submit" disabled={busy || !node}>
              {busy ? t('form.working') : t('file.attachedSubmit')}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
