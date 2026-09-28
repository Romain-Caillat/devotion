import { useCallback, useEffect, useState } from 'react'
import { toast } from 'sonner'
import { Trans, useTranslation } from 'react-i18next'
import type { TFunction } from 'i18next'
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
import { ItemMenuItem } from '@/components/ui/item-menu'
import {
  listDevices,
  registerDevice,
  renameDevice,
  renewDevicePairing,
  revokeDevice,
  type Device,
  type DeviceKind,
  type DevicePairing,
} from '@/lib/api'
import type { Block } from '@/lib/types'
import { errorText } from '@/features/settings/errorText'
import { formatRelativeTime } from '@/lib/format'
import { SettingsItemRow } from '@/features/settings/SettingsItemRow'
import { DeviceScopeFields, EMPTY_SCOPE, scopeInput, scopeIsSet, type DeviceScope } from './DeviceScopeFields'

function statusLine(device: Device, t: TFunction<'devices'>): string {
  if (device.status === 'pending') return t('status.pending')
  if (device.status === 'expired') return t('status.expired')
  const ts = device.lastSeenAt ? new Date(device.lastSeenAt).getTime() : Number.NaN
  if (Number.isNaN(ts)) return t('status.neverActive')
  return t('status.lastActive', { when: formatRelativeTime(ts) })
}

function kindLabel(kind: DeviceKind, t: TFunction<'devices'>): string {
  return kind === 'trusted' ? t('kind.trusted') : t('kind.restricted')
}

type Screen = { kind: 'list' } | { kind: 'add' } | { kind: 'pairing'; pairing: DevicePairing }

interface DevicesPanelProps {
  /** The sidebar tree: the databases and dashboards a restricted device
   *  can be given. */
  pages: Block[]
}

/**
 * access/register-devices — the owner's devices, as a Settings section:
 * list (name, type, last activity), rename, revoke, and add a device. A
 * trusted device signs in as its owner; a restricted one (a wall
 * display) only sees the databases and dashboards picked here.
 */
export function DevicesPanel({ pages }: DevicesPanelProps) {
  const { t } = useTranslation(['devices', 'common'])
  const [devices, setDevices] = useState<Device[] | null>(null)
  const [loadError, setLoadError] = useState<string | null>(null)
  const [screen, setScreen] = useState<Screen>({ kind: 'list' })
  const [pendingRevoke, setPendingRevoke] = useState<Device | null>(null)
  const [revoking, setRevoking] = useState(false)

  const refresh = useCallback(() => {
    listDevices()
      .then((d) => {
        setDevices(d)
        setLoadError(null)
      })
      .catch((e) => setLoadError(errorText(e, 'devices', t('list.loadFailed'))))
  }, [t])
  useEffect(refresh, [refresh])

  const confirmRevoke = async () => {
    if (!pendingRevoke) return
    setRevoking(true)
    try {
      await revokeDevice(pendingRevoke.id)
      toast.success(t('revoke.done', { name: pendingRevoke.name }))
      setPendingRevoke(null)
      refresh()
    } catch (e) {
      toast.error(errorText(e, 'devices', t('revoke.failed')))
    } finally {
      setRevoking(false)
    }
  }

  const showPairing = (pairing: DevicePairing) => {
    setScreen({ kind: 'pairing', pairing })
    refresh()
  }

  return (
    <div className="flex flex-col gap-3">
      <p className="text-sm text-muted-foreground">
        {t('panel.intro')}
      </p>
      {screen.kind === 'pairing' ? (
        <PairingPanel pairing={screen.pairing} onDone={() => setScreen({ kind: 'list' })} />
      ) : screen.kind === 'add' ? (
        <AddDeviceForm
          pages={pages}
          onCancel={() => setScreen({ kind: 'list' })}
          onCreated={showPairing}
        />
      ) : (
        <DeviceList
          devices={devices}
          loadError={loadError}
          onRetry={refresh}
          onAdd={() => setScreen({ kind: 'add' })}
          onRenamed={refresh}
          onRevoke={setPendingRevoke}
          onNewLink={showPairing}
        />
      )}
      <AlertDialog
        open={pendingRevoke !== null}
        onOpenChange={(next) => !next && !revoking && setPendingRevoke(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t('revoke.confirmTitle', { name: pendingRevoke?.name })}</AlertDialogTitle>
            <AlertDialogDescription>
              {t('revoke.confirmBody')}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={revoking}>{t('common:actions.cancel')}</AlertDialogCancel>
            <AlertDialogAction onClick={() => void confirmRevoke()} disabled={revoking}>
              {t('revoke.confirm')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}

function DeviceList({
  devices,
  loadError,
  onRetry,
  onAdd,
  onRenamed,
  onRevoke,
  onNewLink,
}: {
  devices: Device[] | null
  loadError: string | null
  onRetry: () => void
  onAdd: () => void
  onRenamed: () => void
  onRevoke: (d: Device) => void
  onNewLink: (p: DevicePairing) => void
}) {
  const { t } = useTranslation(['devices', 'common'])
  if (loadError) {
    return (
      <div role="alert" className="flex items-center justify-between gap-2 text-destructive">
        <span>{loadError}</span>
        <Button variant="ghost" size="sm" onClick={onRetry}>
          {t('common:actions.retry')}
        </Button>
      </div>
    )
  }
  if (!devices) return <p className="text-muted-foreground">{t('common:status.loading')}</p>
  return (
    <div className="flex flex-col gap-3">
      {devices.length === 0 ? (
        <p className="text-muted-foreground">{t('list.empty')}</p>
      ) : (
        <ul className="flex flex-col gap-2" aria-label={t('list.ariaLabel')}>
          {devices.map((d) => (
            <DeviceRow
              key={d.id}
              device={d}
              onRenamed={onRenamed}
              onRevoke={() => onRevoke(d)}
              onNewLink={onNewLink}
            />
          ))}
        </ul>
      )}
      <div>
        <Button size="sm" onClick={onAdd}>
          {t('list.add')}
        </Button>
      </div>
    </div>
  )
}

function DeviceRow({
  device,
  onRenamed,
  onRevoke,
  onNewLink,
}: {
  device: Device
  onRenamed: () => void
  onRevoke: () => void
  onNewLink: (p: DevicePairing) => void
}) {
  const { t } = useTranslation(['devices', 'common'])
  const [busy, setBusy] = useState(false)

  const saveName = async (next: string) => {
    try {
      await renameDevice(device.id, next)
      onRenamed()
      return true
    } catch (e) {
      toast.error(errorText(e, 'devices', t('row.renameFailed')))
      return false
    }
  }

  const newLink = async () => {
    setBusy(true)
    try {
      onNewLink(await renewDevicePairing(device.id))
    } catch (e) {
      toast.error(errorText(e, 'devices', t('row.newLinkFailed')))
    } finally {
      setBusy(false)
    }
  }

  // Revoke stays visible; Rename and New link are in the row menu.
  return (
    <SettingsItemRow
      name={device.name}
      detail={t('row.detail', { kind: kindLabel(device.kind, t), status: statusLine(device, t) })}
      rename={{ label: t('row.nameLabel'), onSave: saveName }}
      busy={busy}
      menuItems={
        device.status !== 'paired' && (
          <ItemMenuItem disabled={busy} onClick={() => void newLink()}>
            {t('row.newLink')}
          </ItemMenuItem>
        )
      }
      primary={
        <Button variant="ghost" size="sm" onClick={onRevoke} disabled={busy}>
          {t('row.revoke')}
        </Button>
      }
    />
  )
}

function AddDeviceForm({
  pages,
  onCancel,
  onCreated,
}: {
  pages: Block[]
  onCancel: () => void
  onCreated: (p: DevicePairing) => void
}) {
  const { t } = useTranslation(['devices', 'common'])
  const [name, setName] = useState('')
  const [kind, setKind] = useState<DeviceKind>('restricted')
  const [scope, setScope] = useState<DeviceScope>(EMPTY_SCOPE)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const restricted = kind === 'restricted'
  const canSubmit = name.trim().length > 0 && (!restricted || scopeIsSet(scope))

  const submit = async () => {
    if (!canSubmit) return
    setBusy(true)
    setError(null)
    try {
      const pairing = await registerDevice(
        restricted ? { name: name.trim(), kind, ...scopeInput(scope) } : { name: name.trim(), kind },
      )
      onCreated(pairing)
    } catch (e) {
      setError(errorText(e, 'devices', t('add.failed')))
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
        <span className="font-medium">{t('add.nameLabel')}</span>
        <Input
          autoFocus
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder={t('add.namePlaceholder')}
          maxLength={80}
        />
      </label>
      <fieldset className="flex flex-col gap-1">
        <legend className="mb-1 font-medium">{t('kind.legend')}</legend>
        <label className="flex items-start gap-2">
          <input
            type="radio"
            name="device-kind"
            checked={restricted}
            onChange={() => setKind('restricted')}
            className="mt-1"
          />
          <span>
            {t('kind.restricted')} <span className="text-muted-foreground">{t('kind.restrictedHint')}</span>
          </span>
        </label>
        <label className="flex items-start gap-2">
          <input
            type="radio"
            name="device-kind"
            checked={!restricted}
            onChange={() => setKind('trusted')}
            className="mt-1"
          />
          <span>
            {t('kind.trusted')} <span className="text-muted-foreground">{t('kind.trustedHint')}</span>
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
        <Button type="button" variant="ghost" size="sm" onClick={onCancel} disabled={busy}>
          {t('common:actions.cancel')}
        </Button>
        <Button type="submit" size="sm" disabled={!canSubmit || busy}>
          {t('add.submit')}
        </Button>
      </div>
    </form>
  )
}

function PairingPanel({ pairing, onDone }: { pairing: DevicePairing; onDone: () => void }) {
  const { t } = useTranslation(['devices', 'common'])
  const copy = () => {
    void navigator.clipboard?.writeText(pairing.pairingUrl)
    toast.success(t('common:status.linkCopied'))
  }
  return (
    <div className="flex flex-col gap-3" data-testid="device-pairing">
      <p>
        <Trans
          t={t}
          i18nKey="pairing.intro"
          values={{ name: pairing.device.name }}
          components={{ strong: <strong /> }}
        />
      </p>
      <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
        <Input readOnly value={pairing.pairingUrl} aria-label={t('pairing.linkLabel')} className="flex-1" />
        <Button variant="ghost" size="sm" onClick={copy}>
          {t('common:actions.copy')}
        </Button>
      </div>
      <div className="flex justify-end">
        <Button size="sm" onClick={onDone}>
          {t('common:actions.done')}
        </Button>
      </div>
    </div>
  )
}
