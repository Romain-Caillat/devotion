import { useCallback, useEffect, useState } from 'react'
import { KeyRound } from 'lucide-react'
import { toast } from 'sonner'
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
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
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
import { passkeyErrorMessage } from '@/lib/passkeyErrors'
import { errorMessage } from '@/lib/utils'
import { createPasskey, getPasskey, passkeysSupported } from '@/lib/webauthn'

function formatDate(iso: string | null): string {
  if (!iso) return 'never'
  const d = new Date(iso)
  return Number.isNaN(d.getTime()) ? iso : d.toLocaleDateString()
}

/**
 * access/sign-in-without-password — sidebar entry to the account's
 * passkeys: list, rename, remove, add. Adding one to an account that
 * already has a passkey takes a fresh check with an existing one, so a
 * stolen session alone cannot plant a lasting way in.
 */
export function PasskeysButton() {
  const [open, setOpen] = useState(false)
  return (
    <>
      <button
        type="button"
        onClick={() => setOpen(true)}
        className="flex w-full items-center gap-1.5 rounded px-2 py-1 text-left text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
      >
        <KeyRound size={14} aria-hidden />
        <span className="truncate">Passkeys</span>
      </button>
      {open && <PasskeysDialog onClose={() => setOpen(false)} />}
    </>
  )
}

export function PasskeysDialog({ onClose }: { onClose: () => void }) {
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
      .catch((e) => setLoadError(errorMessage(e, 'Could not load passkeys')))
  }, [])
  useEffect(refresh, [refresh])

  const confirmRemove = async () => {
    if (!pendingRemove) return
    setRemoving(true)
    try {
      await removePasskey(pendingRemove.id)
      toast.success(`${pendingRemove.name} removed`)
      setPendingRemove(null)
      refresh()
    } catch (e) {
      toast.error(passkeyErrorMessage(e, 'Could not remove the passkey'))
      setPendingRemove(null)
    } finally {
      setRemoving(false)
    }
  }

  return (
    <>
      <Dialog open onOpenChange={(next) => !next && onClose()}>
        <DialogContent className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>Passkeys</DialogTitle>
            <DialogDescription>
              A passkey signs you in with Face ID, Touch ID, Windows Hello or a security key such
              as a YubiKey, on any device, without a password.
            </DialogDescription>
          </DialogHeader>
          {loadError ? (
            <div role="alert" className="flex items-center justify-between gap-2 text-destructive">
              <span>{loadError}</span>
              <Button variant="ghost" size="sm" onClick={refresh}>
                Retry
              </Button>
            </div>
          ) : !passkeys ? (
            <p className="text-muted-foreground">Loading…</p>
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
                <p className="text-muted-foreground">No passkey yet.</p>
              ) : (
                <ul className="flex flex-col gap-2" aria-label="Passkeys">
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
                  Add a passkey
                </Button>
                {!passkeysSupported() && (
                  <p className="mt-1 text-xs text-muted-foreground">
                    This browser cannot create a passkey here (it needs an https:// address).
                  </p>
                )}
              </div>
            </div>
          )}
        </DialogContent>
      </Dialog>
      <AlertDialog
        open={pendingRemove !== null}
        onOpenChange={(next) => !next && !removing && setPendingRemove(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Remove {pendingRemove?.name}?</AlertDialogTitle>
            <AlertDialogDescription>
              It can no longer sign in to your account. Devices already signed in stay signed in.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={removing}>Cancel</AlertDialogCancel>
            <AlertDialogAction onClick={() => void confirmRemove()} disabled={removing}>
              Remove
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
  const [editing, setEditing] = useState(false)
  const [name, setName] = useState(passkey.name)
  const [busy, setBusy] = useState(false)

  const save = async () => {
    const trimmed = name.trim()
    if (!trimmed || trimmed === passkey.name) {
      setEditing(false)
      setName(passkey.name)
      return
    }
    setBusy(true)
    try {
      await renamePasskey(passkey.id, trimmed)
      setEditing(false)
      onRenamed()
    } catch (e) {
      toast.error(passkeyErrorMessage(e, 'Could not rename the passkey'))
    } finally {
      setBusy(false)
    }
  }

  return (
    <li className="flex items-center justify-between gap-2 rounded-md border border-border bg-card px-2 py-1.5">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        {editing ? (
          <Input
            autoFocus
            value={name}
            aria-label="Passkey name"
            maxLength={80}
            disabled={busy}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void save()
              if (e.key === 'Escape') {
                setEditing(false)
                setName(passkey.name)
              }
            }}
            onBlur={() => void save()}
          />
        ) : (
          <span className="truncate font-medium">{passkey.name}</span>
        )}
        <span className="text-xs text-muted-foreground">
          Added {formatDate(passkey.createdAt)} · Last used {formatDate(passkey.lastUsedAt)}
        </span>
      </div>
      <div className="flex shrink-0 items-center gap-1">
        {!editing && (
          <Button variant="ghost" size="sm" onClick={() => setEditing(true)} disabled={busy}>
            Rename
          </Button>
        )}
        <Button variant="ghost" size="sm" onClick={onRemove} disabled={busy}>
          Remove
        </Button>
      </div>
    </li>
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
      toast.success(`${trimmed} added`)
      onAdded()
    } catch (e) {
      setError(passkeyErrorMessage(e, 'Could not add the passkey'))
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
        <span className="font-medium">Name</span>
        <Input
          autoFocus
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="iPhone, YubiKey…"
          maxLength={80}
        />
      </label>
      {hasPasskey && (
        <p className="text-xs text-muted-foreground">
          First confirm with one of your passkeys, then create the new one.
        </p>
      )}
      {error && (
        <p role="alert" className="text-destructive">
          {error}
        </p>
      )}
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" size="sm" onClick={onCancel} disabled={busy}>
          Cancel
        </Button>
        <Button type="submit" size="sm" disabled={!name.trim() || busy}>
          {busy ? 'Waiting for your passkey…' : 'Add'}
        </Button>
      </div>
    </form>
  )
}
