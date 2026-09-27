import { useCallback, useEffect, useState } from 'react'
import { toast } from 'sonner'
import { useTranslation } from 'react-i18next'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import {
  listPasskeys,
  passkeyRegistrationOptions,
  registerPasskey,
  removePasskey,
  renamePasskey,
  stepUpOptions,
  type Passkey,
} from '@/lib/api'
import { SettingsItemRow } from '@/features/settings/SettingsItemRow'
import { passkeyErrorMessage } from '@/lib/passkeyErrors'
import { apiErrorMessage } from '@/lib/errorMessages'
import { formatDate } from '@/lib/format'
import { createPasskey, getPasskey, passkeysSupported } from '@/lib/webauthn'

/** A server date as a local day, or null when missing or unreadable. */
function day(iso: string | null): string | null {
  if (!iso) return null
  const d = new Date(iso)
  return Number.isNaN(d.getTime()) ? null : formatDate(d)
}

/**
 * access/sign-in-without-password — the account's passkeys, inline in
 * Settings: list, rename, remove, add. Adding one to an account that
 * already has a passkey takes a fresh check with an existing one, so a
 * stolen session alone cannot plant a lasting way in.
 */
export function PasskeysPanel() {
  const { t } = useTranslation(['auth', 'common'])
  const [passkeys, setPasskeys] = useState<Passkey[] | null>(null)
  const [loadError, setLoadError] = useState<string | null>(null)
  const [adding, setAdding] = useState(false)
  const [pendingRemove, setPendingRemove] = useState<Passkey | null>(null)
  const [removing, setRemoving] = useState(false)

  const refresh = useCallback(() => {
    listPasskeys()
      .then((list) => {
        setPasskeys(list)
        setLoadError(null)
      })
      .catch((e) => setLoadError(apiErrorMessage(e, 'auth') ?? t('passkeys.loadFailed')))
  }, [t])
  useEffect(refresh, [refresh])

  const confirmRemove = async () => {
    if (!pendingRemove) return
    setRemoving(true)
    try {
      await removePasskey(pendingRemove.id)
      toast.success(t('passkeys.removed', { name: pendingRemove.name }))
      setPendingRemove(null)
      refresh()
    } catch (e) {
      toast.error(passkeyErrorMessage(e, t('passkeys.removeFailed')))
      setPendingRemove(null)
    } finally {
      setRemoving(false)
    }
  }

  return (
    <>
      <div className="flex flex-col gap-3">
        <p className="text-muted-foreground">
          {t('passkeys.intro')}
        </p>
        {loadError ? (
          <div role="alert" className="flex items-center justify-between gap-2 text-destructive">
            <span>{loadError}</span>
            <Button variant="ghost" size="sm" onClick={refresh}>
              {t('common:actions.retry')}
            </Button>
          </div>
        ) : !passkeys ? (
          <p className="text-muted-foreground">{t('common:status.loading')}</p>
        ) : adding ? (
          <AddPasskeyForm
            hasPasskey={passkeys.length > 0}
            onCancel={() => setAdding(false)}
            onAdded={() => {
              setAdding(false)
              refresh()
            }}
          />
        ) : (
          <div className="flex flex-col gap-3">
            {passkeys.length === 0 ? (
              <p className="text-muted-foreground">{t('passkeys.empty')}</p>
            ) : (
              <ul className="flex flex-col gap-2" aria-label={t('passkeys.ariaLabel')}>
                {passkeys.map((p) => (
                  <PasskeyRow
                    key={p.id}
                    passkey={p}
                    onRenamed={refresh}
                    onRemove={() => setPendingRemove(p)}
                  />
                ))}
              </ul>
            )}
            <div>
              <Button size="sm" onClick={() => setAdding(true)} disabled={!passkeysSupported()}>
                {t('passkeys.add')}
              </Button>
              {!passkeysSupported() && (
                <p className="mt-1 text-xs text-muted-foreground">
                  {t('passkeys.unsupported')}
                </p>
              )}
            </div>
          </div>
        )}
      </div>
      <AlertDialog
        open={pendingRemove !== null}
        onOpenChange={(next) => !next && !removing && setPendingRemove(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t('passkeys.removeTitle', { name: pendingRemove?.name })}</AlertDialogTitle>
            <AlertDialogDescription>
              {t('passkeys.removeBody')}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={removing}>{t('common:actions.cancel')}</AlertDialogCancel>
            <AlertDialogAction onClick={() => void confirmRemove()} disabled={removing}>
              {t('common:actions.remove')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}

function PasskeyRow({
  passkey,
  onRenamed,
  onRemove,
}: {
  passkey: Passkey
  onRenamed: () => void
  onRemove: () => void
}) {
  const { t } = useTranslation(['auth', 'common'])
  const saveName = async (next: string) => {
    try {
      await renamePasskey(passkey.id, next)
      onRenamed()
      return true
    } catch (e) {
      toast.error(passkeyErrorMessage(e, t('passkeys.renameFailed')))
      return false
    }
  }

  // Remove stays visible; Rename is in the row menu.
  const added = day(passkey.createdAt) ?? '—'
  const used = day(passkey.lastUsedAt)
  return (
    <SettingsItemRow
      name={passkey.name}
      detail={used ? t('passkeys.detail', { added, used }) : t('passkeys.detailNeverUsed', { added })}
      rename={{ label: t('passkeys.nameLabel'), maxLength: 80, onSave: saveName }}
      primary={
        <Button variant="ghost" size="sm" onClick={onRemove}>
          {t('common:actions.remove')}
        </Button>
      }
    />
  )
}

function AddPasskeyForm({
  hasPasskey,
  onCancel,
  onAdded,
}: {
  hasPasskey: boolean
  onCancel: () => void
  onAdded: () => void
}) {
  const { t } = useTranslation(['auth', 'common'])
  const [name, setName] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const submit = async () => {
    const trimmed = name.trim()
    if (!trimmed) return
    setBusy(true)
    setError(null)
    try {
      // An account that already has a passkey proves it holds one now.
      let stepUp
      if (hasPasskey) {
        const check = await stepUpOptions('add_passkey')
        stepUp = { ceremonyId: check.ceremonyId, credential: await getPasskey(check.options) }
      }
      const challenge = await passkeyRegistrationOptions(stepUp)
      const credential = await createPasskey(challenge.options)
      await registerPasskey(challenge.ceremonyId, credential, trimmed)
      toast.success(t('passkeys.added', { name: trimmed }))
      onAdded()
    } catch (e) {
      setError(passkeyErrorMessage(e, t('passkeys.addFailed')))
    } finally {
      setBusy(false)
    }
  }

  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault()
        void submit()
      }}
    >
      <label className="flex flex-col gap-1">
        <span className="font-medium">{t('passkeys.formNameLabel')}</span>
        <Input
          autoFocus
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder={t('passkeys.namePlaceholder')}
          maxLength={80}
        />
      </label>
      {hasPasskey && (
        <p className="text-xs text-muted-foreground">
          {t('passkeys.stepUpHint')}
        </p>
      )}
      {error && (
        <p role="alert" className="text-destructive">
          {error}
        </p>
      )}
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" size="sm" onClick={onCancel} disabled={busy}>
          {t('common:actions.cancel')}
        </Button>
        <Button type="submit" size="sm" disabled={!name.trim() || busy}>
          {busy ? t('passkeys.waiting') : t('common:actions.add')}
        </Button>
      </div>
    </form>
  )
}
