import { useCallback, useEffect, useMemo, useState } from 'react'
import { MonitorSmartphone } from 'lucide-react'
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
  listDevices,
  registerDevice,
  renameDevice,
  renewDevicePairing,
  revokeDevice,
  type Device,
  type DeviceAction,
  type DeviceKind,
  type DevicePairing,
} from '@/lib/api'
import { parseDashboardLayout, type Block } from '@/lib/types'
import { blockTitle, errorMessage } from '@/lib/utils'

function formatWhen(iso: string | null): string {
  if (!iso) return 'never'
  const ts = new Date(iso).getTime()
  if (Number.isNaN(ts)) return iso
  const mins = Math.round((Date.now() - ts) / 60000)
  if (mins < 1) return 'just now'
  if (mins < 60) return `${mins} min ago`
  if (mins < 1440) return `${Math.round(mins / 60)} h ago`
  return `${Math.round(mins / 1440)} d ago`
}

function statusLine(device: Device): string {
  if (device.status === 'pending') return 'Waiting for pairing'
  if (device.status === 'expired') return 'Pairing link expired'
  return `Last active ${formatWhen(device.lastSeenAt)}`
}

const KIND_LABEL: Record<DeviceKind, string> = {
  trusted: 'Trusted',
  restricted: 'Restricted',
}

const ACTIONS: { value: DeviceAction; label: string }[] = [
  { value: 'create_entry', label: 'Add entries to its databases' },
  { value: 'update_entry', label: 'Edit entries of its databases' },
]

interface DevicesButtonProps {
  /** The sidebar tree: the databases and dashboards a restricted device
   *  can be given. */
  pages: Block[]
}

/**
 * access/register-devices — sidebar entry to the owner's devices: list
 * (name, type, last activity), rename, revoke, and add a device. A
 * trusted device signs in as its owner; a restricted one (a wall
 * display) only sees the databases and dashboards picked here.
 */
export function DevicesButton({ pages }: DevicesButtonProps) {
  const [open, setOpen] = useState(false)
  return (
    <>
      <button
        type="button"
        onClick={() => setOpen(true)}
        className="flex w-full items-center gap-1.5 rounded px-2 py-1 text-left text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
      >
        <MonitorSmartphone size={14} aria-hidden />
        <span className="truncate">Devices</span>
      </button>
      {open && <DevicesDialog pages={pages} onClose={() => setOpen(false)} />}
    </>
  )
}

type Screen = { kind: 'list' } | { kind: 'add' } | { kind: 'pairing'; pairing: DevicePairing }

function DevicesDialog({ pages, onClose }: { pages: Block[]; onClose: () => void }) {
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
      .catch((e) => setLoadError(errorMessage(e, 'Could not load devices')))
  }, [])
  useEffect(refresh, [refresh])

  const confirmRevoke = async () => {
    if (!pendingRevoke) return
    setRevoking(true)
    try {
      await revokeDevice(pendingRevoke.id)
      toast.success(`${pendingRevoke.name} no longer has access`)
      setPendingRevoke(null)
      refresh()
    } catch (e) {
      toast.error(errorMessage(e, 'Could not revoke the device'))
    } finally {
      setRevoking(false)
    }
  }

  const showPairing = (pairing: DevicePairing) => {
    setScreen({ kind: 'pairing', pairing })
    refresh()
  }

  return (
    <>
      <Dialog open onOpenChange={(next) => !next && onClose()}>
        <DialogContent className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>Devices</DialogTitle>
            <DialogDescription>
              A trusted device signs in as you. A restricted device, such as a wall display,
              only sees the databases and dashboards you pick, read-only unless you allow more.
            </DialogDescription>
          </DialogHeader>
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
        </DialogContent>
      </Dialog>
      <AlertDialog
        open={pendingRevoke !== null}
        onOpenChange={(next) => !next && !revoking && setPendingRevoke(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Revoke {pendingRevoke?.name}?</AlertDialogTitle>
            <AlertDialogDescription>
              The device loses all access immediately. To use it again, add it as a new device.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={revoking}>Cancel</AlertDialogCancel>
            <AlertDialogAction onClick={() => void confirmRevoke()} disabled={revoking}>
              Revoke
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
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
  if (loadError) {
    return (
      <div role="alert" className="flex items-center justify-between gap-2 text-destructive">
        <span>{loadError}</span>
        <Button variant="ghost" size="sm" onClick={onRetry}>
          Retry
        </Button>
      </div>
    )
  }
  if (!devices) return <p className="text-muted-foreground">Loading…</p>
  return (
    <div className="flex flex-col gap-3">
      {devices.length === 0 ? (
        <p className="text-muted-foreground">No devices yet.</p>
      ) : (
        <ul className="flex flex-col gap-2" aria-label="Devices">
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
          Add device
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
  const [editing, setEditing] = useState(false)
  const [name, setName] = useState(device.name)
  const [busy, setBusy] = useState(false)

  const save = async () => {
    const trimmed = name.trim()
    if (!trimmed || trimmed === device.name) {
      setEditing(false)
      setName(device.name)
      return
    }
    setBusy(true)
    try {
      await renameDevice(device.id, trimmed)
      setEditing(false)
      onRenamed()
    } catch (e) {
      toast.error(errorMessage(e, 'Could not rename the device'))
    } finally {
      setBusy(false)
    }
  }

  const newLink = async () => {
    setBusy(true)
    try {
      onNewLink(await renewDevicePairing(device.id))
    } catch (e) {
      toast.error(errorMessage(e, 'Could not create a new link'))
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
            aria-label="Device name"
            disabled={busy}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void save()
              if (e.key === 'Escape') {
                setEditing(false)
                setName(device.name)
              }
            }}
            onBlur={() => void save()}
          />
        ) : (
          <span className="truncate font-medium">{device.name}</span>
        )}
        <span className="text-xs text-muted-foreground">
          {KIND_LABEL[device.kind]} · {statusLine(device)}
        </span>
      </div>
      <div className="flex shrink-0 items-center gap-1">
        {!editing && (
          <Button variant="ghost" size="sm" onClick={() => setEditing(true)} disabled={busy}>
            Rename
          </Button>
        )}
        {device.status !== 'paired' && (
          <Button variant="ghost" size="sm" onClick={() => void newLink()} disabled={busy}>
            New link
          </Button>
        )}
        <Button variant="ghost" size="sm" onClick={onRevoke} disabled={busy}>
          Revoke
        </Button>
      </div>
    </li>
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
  const [name, setName] = useState('')
  const [kind, setKind] = useState<DeviceKind>('restricted')
  const [dashboards, setDashboards] = useState<Set<string>>(new Set())
  const [databases, setDatabases] = useState<Set<string>>(new Set())
  const [actions, setActions] = useState<Set<DeviceAction>>(new Set())
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const allDashboards = useMemo(() => pages.filter((p) => p.type === 'dashboard'), [pages])
  const allDatabases = useMemo(() => pages.filter((p) => p.type === 'collection'), [pages])

  const toggleDashboard = (dashboard: Block) => {
    const next = new Set(dashboards)
    if (next.has(dashboard.id)) {
      next.delete(dashboard.id)
    } else {
      next.add(dashboard.id)
      // A dashboard's widgets read their databases: allow those too, or
      // the wall would show them as missing. They stay visible (and
      // removable) in the list below.
      const known = new Set(allDatabases.map((d) => d.id))
      const sources = parseDashboardLayout(dashboard.properties)
        .map((w) => w.dataSourceId)
        .filter((id): id is string => id !== null && known.has(id))
      if (sources.length > 0) setDatabases((prev) => new Set([...prev, ...sources]))
    }
    setDashboards(next)
  }

  const toggle = <T,>(set: Set<T>, value: T, apply: (s: Set<T>) => void) => {
    const next = new Set(set)
    if (next.has(value)) next.delete(value)
    else next.add(value)
    apply(next)
  }

  const restricted = kind === 'restricted'
  const canSubmit =
    name.trim().length > 0 && (!restricted || dashboards.size > 0 || databases.size > 0)

  const submit = async () => {
    if (!canSubmit) return
    setBusy(true)
    setError(null)
    try {
      const pairing = await registerDevice(
        restricted
          ? {
              name: name.trim(),
              kind,
              allowedDashboards: [...dashboards],
              allowedDatabases: [...databases],
              allowedActions: databases.size > 0 ? [...actions] : [],
            }
          : { name: name.trim(), kind },
      )
      onCreated(pairing)
    } catch (e) {
      setError(errorMessage(e, 'Could not add the device'))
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
          placeholder="Kitchen wall"
          maxLength={80}
        />
      </label>
      <fieldset className="flex flex-col gap-1">
        <legend className="mb-1 font-medium">Type</legend>
        <label className="flex items-start gap-2">
          <input
            type="radio"
            name="device-kind"
            checked={restricted}
            onChange={() => setKind('restricted')}
            className="mt-1"
          />
          <span>
            Restricted <span className="text-muted-foreground">— a wall display or shared tablet; sees only what you pick</span>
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
            Trusted <span className="text-muted-foreground">— your own phone or computer; signs in as you</span>
          </span>
        </label>
      </fieldset>
      {restricted && (
        <div className="flex max-h-64 flex-col gap-3 overflow-y-auto">
          <PickList
            legend="Dashboards"
            empty="No dashboards yet."
            items={allDashboards}
            selected={dashboards}
            onToggle={toggleDashboard}
          />
          <PickList
            legend="Databases"
            empty="No databases yet."
            items={allDatabases}
            selected={databases}
            onToggle={(b) => toggle(databases, b.id, setDatabases)}
          />
          <fieldset className="flex flex-col gap-1">
            <legend className="mb-1 font-medium">Allowed actions</legend>
            <p className="text-xs text-muted-foreground">Viewing is always allowed.</p>
            {ACTIONS.map((a) => (
              <label key={a.value} className="flex items-center gap-2">
                <input
                  type="checkbox"
                  checked={actions.has(a.value)}
                  disabled={databases.size === 0}
                  onChange={() => toggle(actions, a.value, setActions)}
                />
                <span>{a.label}</span>
              </label>
            ))}
          </fieldset>
        </div>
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
        <Button type="submit" size="sm" disabled={!canSubmit || busy}>
          Create pairing link
        </Button>
      </div>
    </form>
  )
}

function PickList({
  legend,
  empty,
  items,
  selected,
  onToggle,
}: {
  legend: string
  empty: string
  items: Block[]
  selected: Set<string>
  onToggle: (b: Block) => void
}) {
  return (
    <fieldset className="flex flex-col gap-1">
      <legend className="mb-1 font-medium">{legend}</legend>
      {items.length === 0 && <p className="text-xs text-muted-foreground">{empty}</p>}
      {items.map((b) => (
        <label key={b.id} className="flex items-center gap-2">
          <input type="checkbox" checked={selected.has(b.id)} onChange={() => onToggle(b)} />
          <span className="truncate">{blockTitle(b, 'Untitled')}</span>
        </label>
      ))}
    </fieldset>
  )
}

function PairingPanel({ pairing, onDone }: { pairing: DevicePairing; onDone: () => void }) {
  const copy = () => {
    void navigator.clipboard?.writeText(pairing.pairingUrl)
    toast.success('Link copied')
  }
  return (
    <div className="flex flex-col gap-3" data-testid="device-pairing">
      <p>
        Open this link on <strong>{pairing.device.name}</strong>. It works once, within 15
        minutes. Anyone who opens it first gets the device's access, so send it only to the
        device itself.
      </p>
      <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
        <Input readOnly value={pairing.pairingUrl} aria-label="Pairing link" className="flex-1" />
        <Button variant="ghost" size="sm" onClick={copy}>
          Copy
        </Button>
      </div>
      <div className="flex justify-end">
        <Button size="sm" onClick={onDone}>
          Done
        </Button>
      </div>
    </div>
  )
}
