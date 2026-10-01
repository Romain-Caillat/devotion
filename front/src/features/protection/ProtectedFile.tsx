import { useEffect, useId, useState } from 'react'
import { Download, Eye, FileLock2 } from 'lucide-react'
import { toast } from 'sonner'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import type { ClearFile, FileEncryption } from '@/lib/crypto/files'
import type { Level } from '@/lib/crypto/keys'
import { levelHasKey } from '@/lib/crypto/protect'
import { unlockSession } from '@/lib/crypto/session'
import { useLevelUnlocked } from '@/lib/crypto/useUnlockSession'
import { type ProtectedFileNode, fetchProtectedFile, previewKind, saveClearFile, uploadProtectedFile } from './fileProtection'
import { protectionErrorText } from './protectionText'
import { stayInDialog } from './ProtectDialog'
import { GrantPasskeyLink, toastProtectionError } from './grantLink'

export interface ProtectFileDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  nodeType: string
  /** Receives the node to put in the page, once the upload is done. */
  onUploaded: (node: ProtectedFileNode) => void
}

/** "Protéger un fichier": the level, the clear hint, the file. The
 *  file is encrypted here before it is uploaded. */
export function ProtectFileDialog({ open, onOpenChange, nodeType, onUploaded }: ProtectFileDialogProps) {
  const { t } = useTranslation(['protection', 'common'])
  const ids = useId()
  const yubikeyHere = unlockSession.canUnlock('yubikey')
  const [level, setLevel] = useState<Level>('secret')
  const [preview, setPreview] = useState('')
  const [file, setFile] = useState<File | null>(null)
  const [firstKey, setFirstKey] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [failure, setFailure] = useState<unknown>(null)

  useEffect(() => {
    if (!open) return
    setLevel('secret')
    setPreview('')
    setFile(null)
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
    if (!file || busy) return
    setBusy(true)
    setError(null)
    setFailure(null)
    try {
      onUploaded(await uploadProtectedFile(file, level, preview.trim() || undefined, nodeType))
      onOpenChange(false)
    } catch (err) {
      setError(protectionErrorText(err, t('file.uploadFailed')))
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
            <DialogTitle>{t('file.title')}</DialogTitle>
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
                  disabled={choice === 'yubikey' && !yubikeyHere}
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
          <label className="flex flex-col gap-1 text-xs">
            <span className="font-medium">{t('file.pick')}</span>
            <input type="file" onChange={(e) => setFile(e.target.files?.[0] ?? null)} className="text-sm" />
          </label>
          <label className="flex flex-col gap-1 text-xs">
            <span className="font-medium">{t('form.preview')}</span>
            <input
              type="text"
              value={preview}
              onChange={(e) => setPreview(e.target.value)}
              maxLength={200}
              autoComplete="off"
              className="rounded border border-input bg-background px-2 py-1 text-sm pointer-coarse:min-h-11 focus:outline-none focus:ring-1 focus:ring-ring"
            />
          </label>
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
            <Button type="submit" disabled={busy || !file}>
              {busy ? t('form.working') : t('form.submit')}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

export interface ProtectedFileViewProps {
  /** The hint stored as the node's name ('' for none). */
  name: string
  encryption: FileEncryption
  /** Signed address of the ciphertext; null when this reader gets none. */
  href: string | null | undefined
}

/**
 * A protected attachment in a page: "🔒 Fichier protégé · hint", with
 * Aperçu (images and PDFs) and Télécharger, both decrypting on this
 * device after the passkey. The preview closes when the level locks.
 */
export function ProtectedFileView({ name, encryption, href }: ProtectedFileViewProps) {
  const { t } = useTranslation(['protection', 'common'])
  const level = encryption.level
  const unlocked = useLevelUnlocked(level)
  const [busy, setBusy] = useState(false)
  const [opened, setOpened] = useState<{ file: ClearFile; url: string | null } | null>(null)

  useEffect(() => {
    if (!unlocked) setOpened(null)
  }, [unlocked])
  useEffect(() => {
    const url = opened?.url
    return () => {
      if (url) URL.revokeObjectURL(url)
    }
  }, [opened])

  const label = name ? t('file.labelWithPreview', { preview: name }) : t('file.label')

  const open = async (then: 'preview' | 'download') => {
    if (busy) return
    if (!href) {
      toast.error(t('file.unavailable'))
      return
    }
    setBusy(true)
    try {
      const file = await fetchProtectedFile(href, encryption)
      if (then === 'download') {
        saveClearFile(file)
      } else {
        const kind = previewKind(file.type)
        const url = kind ? URL.createObjectURL(new Blob([new Uint8Array(file.bytes)], { type: file.type })) : null
        setOpened({ file, url })
      }
    } catch (err) {
      toastProtectionError(err, protectionErrorText(err, t('file.openFailed')))
    } finally {
      setBusy(false)
    }
  }

  const blocked = level === 'yubikey' && !unlockSession.canUnlock('yubikey')
  const kind = opened ? previewKind(opened.file.type) : null

  return (
    <span className="flex items-center gap-1.5 rounded px-1 py-1 text-sm" contentEditable={false}>
      <FileLock2 className="size-5 shrink-0" aria-hidden="true" />
      <span className="min-w-0 truncate">{label}</span>
      {blocked ? (
        <Popover>
          <PopoverTrigger className="rounded px-1.5 py-0.5 text-xs text-primary hover:underline pointer-coarse:min-h-11">
            {t('value.openInApp')}
          </PopoverTrigger>
          <PopoverContent className="w-72 text-xs">{t('value.openInAppDetail')}</PopoverContent>
        </Popover>
      ) : (
        <>
          <Button type="button" size="xs" variant="ghost" disabled={busy} onClick={() => void open('preview')}>
            <Eye aria-hidden="true" />
            {t('file.preview')}
          </Button>
          <Button type="button" size="xs" variant="ghost" disabled={busy} onClick={() => void open('download')}>
            <Download aria-hidden="true" />
            {t('file.download')}
          </Button>
        </>
      )}
      <Dialog open={opened !== null} onOpenChange={(next) => !next && setOpened(null)}>
        <DialogContent className="sm:max-w-3xl">
          <DialogHeader>
            <DialogTitle className="truncate">{opened?.file.name}</DialogTitle>
          </DialogHeader>
          {opened && kind === 'image' && opened.url && (
            <img src={opened.url} alt={t('file.previewAriaLabel', { name: opened.file.name })} className="max-h-[70vh] w-full object-contain" />
          )}
          {opened && kind === 'pdf' && opened.url && (
            <iframe
              src={opened.url}
              title={t('file.previewAriaLabel', { name: opened.file.name })}
              className="h-[70vh] w-full rounded border"
            />
          )}
          {opened && !kind && <p className="text-sm text-muted-foreground">{t('file.noPreview')}</p>}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => opened && saveClearFile(opened.file)}>
              <Download aria-hidden="true" />
              {t('file.download')}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </span>
  )
}
