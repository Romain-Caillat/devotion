import { Fragment, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { Navigate, useNavigate, useParams } from 'react-router'
import { useTranslation } from 'react-i18next'
import { RouteFallback } from '@/components/RouteFallback'
import {
  ApiError,
  tooManyAttemptsMessage,
  getDeviceSelf,
  pairDevice,
  setDeviceMode,
  unpairDevice,
  type DeviceSelf,
} from '@/lib/api'
import { forgetPairedDevice, getPairedDevice, rememberPairedDevice } from '@/lib/pairedDevice'
import { onServerBack } from '@/lib/offline/connectivity'
import {
  activateDevice,
  deactivateDevice,
  deviceSelf,
  forgetDeviceVault,
  rememberDeviceSelf,
} from '@/lib/offline/deviceVault'

/** How often an idle wall checks it still has access, so a revoked
 *  display goes blank without waiting for someone to touch it. */
const HEARTBEAT_MS = 30_000

function Centered({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="flex min-h-screen flex-col items-center justify-center gap-3 px-6 text-center">
      <h1 className="text-2xl font-semibold text-foreground">{title}</h1>
      {children}
    </div>
  )
}

/** The screen a revoked display shows: nothing of what it used to. */
export function DeviceDisconnected() {
  const { t } = useTranslation('devices')
  return (
    <Centered title={t('surface.disconnectedTitle')}>
      <p className="max-w-md text-sm text-muted-foreground">{t('surface.disconnectedBody')}</p>
    </Centered>
  )
}

/** Forget this browser's pairing after a revoke: first the wall's
 *  vault (all of it), then the marker and the device cookie. */
async function forgetDevice(deviceId: string | null) {
  if (deviceId) await forgetDeviceVault(deviceId).catch(() => undefined)
  forgetPairedDevice()
  void unpairDevice().catch(() => {})
}

function isRevoked(e: unknown): boolean {
  return e instanceof ApiError && e.code === 'INVALID_DEVICE_TOKEN'
}

/**
 * Wraps a device surface: device mode on, the wall's own vault open
 * (platform/work-offline: it keeps its dashboards through a network
 * cut), a heartbeat that notices a revoke while the wall sits idle, and
 * the blank "disconnected" screen once it happened.
 *
 * Children render once the vault is open and the device knows itself
 * (from the server, or from its last check kept in the vault); `self`
 * is null only when neither could say.
 */
function DeviceSession({
  children,
}: {
  children: (self: DeviceSelf | null) => ReactNode
}) {
  const [revoked, setRevoked] = useState(false)
  const [self, setSelf] = useState<DeviceSelf | null>(null)
  const [settled, setSettled] = useState(false)
  // Read before anything can forget it: a revoke wipes this device's vault.
  const [deviceId] = useState(() => getPairedDevice()?.id ?? null)
  // The API client speaks for the device while this is mounted, and the
  // wall's vault owns the slot. Set during the first render and again
  // in a layout effect: the children's effects (the dashboard fetch)
  // run before a parent's plain effect, and their very first request
  // must already carry the device mode.
  useState(() => {
    setDeviceMode(true, () => setRevoked(true))
    if (deviceId) void activateDevice(deviceId)
    return null
  })
  useLayoutEffect(() => {
    setDeviceMode(true, () => setRevoked(true))
    if (deviceId) void activateDevice(deviceId)
    return () => {
      setDeviceMode(false)
      deactivateDevice()
    }
  }, [deviceId])

  useEffect(() => {
    if (revoked) {
      void forgetDevice(deviceId)
      return
    }
    let cancelled = false
    const check = () =>
      getDeviceSelf()
        .then(async (s) => {
          if (cancelled) return
          await rememberDeviceSelf(s)
          if (cancelled) return
          setSelf(s)
          setSettled(true)
        })
        .catch((e) => {
          if (cancelled) return
          if (isRevoked(e)) setRevoked(true)
          else setSettled(true)
        })
    void (async () => {
      // An offline start shows what the wall knew at its last check.
      if (deviceId) await activateDevice(deviceId).catch(() => null)
      if (cancelled) return
      const known = deviceSelf()
      if (known) {
        setSelf((s) => s ?? known)
        setSettled(true)
      }
      await check()
    })()
    const timer = setInterval(() => void check(), HEARTBEAT_MS)
    return () => {
      cancelled = true
      clearInterval(timer)
    }
  }, [revoked, deviceId])

  // An unattended wall shown from its own copy reads again, fresh, once
  // the server answers again: its screens mount anew.
  const [epoch, setEpoch] = useState(0)
  useEffect(() => onServerBack(() => setEpoch((e) => e + 1)), [])

  if (revoked) return <DeviceDisconnected />
  if (!settled) return <RouteFallback />
  return <Fragment key={epoch}>{children(self)}</Fragment>
}

/**
 * `/wall/:id` on a paired restricted device: the wall, read through the
 * device's own access. Read-only unless the device may add entries.
 */
export function DeviceWall({ wall }: { wall: (readOnly: boolean) => ReactNode }) {
  return (
    <DeviceSession>
      {(self) => wall(!(self?.allowedActions.includes('create_entry') ?? false))}
    </DeviceSession>
  )
}

/**
 * `/device` — a paired display's home: straight to its dashboard when
 * it has one, a picker when it has several.
 */
export function DeviceHome() {
  const { t } = useTranslation('devices')
  const paired = getPairedDevice()
  if (!paired) return <Navigate to="/" replace />
  return (
    <DeviceSession>
      {(self) =>
        !self ? (
          // Neither the server nor this device's last check can say.
          <Centered title={paired.name}>
            <p className="max-w-md text-sm text-muted-foreground">
              {t('codes.OFFLINE_UNAVAILABLE', { ns: 'errors' })}
            </p>
          </Centered>
        ) : self.dashboards.length === 1 ? (
          <Navigate to={`/wall/${self.dashboards[0].id}`} replace />
        ) : (
          <Centered title={self.name}>
            {self.dashboards.length === 0 ? (
              <p className="max-w-md text-sm text-muted-foreground">
                {t('surface.noDashboard')}
              </p>
            ) : (
              <ul className="flex flex-col gap-2">
                {self.dashboards.map((d) => (
                  <li key={d.id}>
                    <a
                      href={`/wall/${d.id}`}
                      className="text-lg text-primary underline-offset-4 hover:underline"
                    >
                      {d.title || t('surface.untitledDashboard')}
                    </a>
                  </li>
                ))}
              </ul>
            )}
          </Centered>
        )
      }
    </DeviceSession>
  )
}

/**
 * `/pair/:code` — opened on the new device from the owner's pairing
 * link. A trusted device ends up signed in; a restricted one becomes a
 * wall. The code is used once, whatever happens next.
 */
export function PairDeviceRoute() {
  const { code } = useParams<{ code: string }>()
  const { t } = useTranslation('devices')
  const navigate = useNavigate()
  const [error, setError] = useState<string | null>(null)
  const startedRef = useRef(false)

  useEffect(() => {
    // The code is single-use: StrictMode's second effect run must not
    // spend it again (and would then report a failure).
    if (startedRef.current || !code) return
    startedRef.current = true
    pairDevice(code)
      .then((result) => {
        if (result.kind === 'restricted') {
          rememberPairedDevice({ id: result.deviceId, name: result.name })
          navigate('/device', { replace: true })
        } else {
          forgetPairedDevice()
          // A full load, so the session starts from the new refresh
          // cookie like any sign-in.
          window.location.replace('/')
        }
      })
      .catch((e) => {
        setError(
          tooManyAttemptsMessage(e) ??
          (e instanceof ApiError && e.code === 'INVALID_PAIRING_CODE'
            ? t('errors.INVALID_PAIRING_CODE')
            : t('surface.pairFailed')),
        )
      })
  }, [code, navigate, t])

  if (error) {
    return (
      <Centered title={t('surface.pairFailedTitle')}>
        <p className="max-w-md text-sm text-muted-foreground">{error}</p>
      </Centered>
    )
  }
  return (
    <Centered title={t('surface.pairing')} />
  )
}
