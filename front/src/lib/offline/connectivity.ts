/**
 * platform/work-offline, step 1 — is the server reachable right now?
 *
 * Two signals: the browser says it is offline, or requests to our
 * server get no answer (or a gateway error: the proxy is up, the
 * server is not). Every request reports what it saw; while the server
 * is unreachable a light probe of `/api/health` notices its return,
 * and listeners (the queues) resend what waits.
 */

import { apiUrl } from '../serverOrigin'

const probeUrl = () => apiUrl('/health')
const PROBE_MIN_MS = 5_000
const PROBE_MAX_MS = 60_000

let serverReachable = true
let probeTimer: ReturnType<typeof setTimeout> | null = null
let probeDelay = PROBE_MIN_MS
const listeners = new Set<() => void>()
const backListeners = new Set<() => void>()

function browserOnline(): boolean {
  return typeof navigator === 'undefined' || navigator.onLine !== false
}

/** True when the browser is offline or the server does not answer. */
export function isOffline(): boolean {
  return !browserOnline() || !serverReachable
}

function emit() {
  listeners.forEach((l) => l())
}

function comeBack() {
  backListeners.forEach((l) => l())
}

function scheduleProbe() {
  if (probeTimer || typeof window === 'undefined') return
  probeTimer = setTimeout(() => {
    probeTimer = null
    if (serverReachable) return
    if (!browserOnline()) {
      scheduleProbe()
      return
    }
    fetch(probeUrl(), { credentials: 'omit', cache: 'no-store' }).then(
      (r) => reportServerAnswer(r.status),
      () => {
        probeDelay = Math.min(probeDelay * 2, PROBE_MAX_MS)
        scheduleProbe()
      },
    )
  }, probeDelay)
}

/** A request to our server got an answer with this status. */
export function reportServerAnswer(status: number): void {
  if (status === 502 || status === 503 || status === 504) {
    reportServerUnreachable()
    return
  }
  if (serverReachable) return
  serverReachable = true
  probeDelay = PROBE_MIN_MS
  if (probeTimer) clearTimeout(probeTimer)
  probeTimer = null
  emit()
  comeBack()
}

/** A request to our server got no answer at all. */
export function reportServerUnreachable(): void {
  if (!serverReachable) return
  serverReachable = false
  emit()
  scheduleProbe()
}

export function subscribeConnectivity(listener: () => void): () => void {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

/** Called when the server answers again after being unreachable. */
export function onServerBack(listener: () => void): () => void {
  backListeners.add(listener)
  return () => backListeners.delete(listener)
}

/** Test-only. */
export function resetConnectivityForTests(): void {
  serverReachable = true
  if (probeTimer) clearTimeout(probeTimer)
  probeTimer = null
  probeDelay = PROBE_MIN_MS
}

if (typeof window !== 'undefined') {
  window.addEventListener('online', emit)
  window.addEventListener('offline', emit)
}
