import { useSyncExternalStore } from 'react'
import { apiRequest } from './api'

/**
 * dashboards/live-widgets — the operator's live collector, read through
 * `GET /api/live` (administrators only). The answer comes from outside
 * Devotion: every value is checked here and drawn as text.
 */

/** Mirrors `LIVE_PANELS` in `widget_service.rs`. */
export const LIVE_PANELS = ['services', 'minecraft', 'jellyfin'] as const
export type LivePanel = (typeof LIVE_PANELS)[number]

export interface LiveService {
  name: string
  url: string | null
  status: 'up' | 'slow' | 'down'
  ms: number | null
  icon: string | null
}

export interface LiveMinecraft {
  online: boolean
  title: string
  address: string
  url: string | null
  playersOnline: number
  playersMax: number
  players: string[]
}

export interface LiveStream {
  user: string
  title: string
  detail: string
  device: string
  paused: boolean
  /** What the server does for it: nothing, sound or container only, or the picture. */
  mode: 'direct' | 'light' | 'video'
  /** Seconds. */
  position: number
  /** Seconds; 0 when unknown (live TV). */
  duration: number
}

export interface LiveJellyfin {
  online: boolean
  url: string | null
  streams: LiveStream[]
}

export interface LiveData {
  services: LiveService[]
  /** null when the collector does not send this panel. */
  minecraft: LiveMinecraft | null
  jellyfin: LiveJellyfin | null
}

export type LiveState =
  | { status: 'loading' }
  | { status: 'ready'; data: LiveData }
  | { status: 'failed'; error: unknown }

/** How often a visible dashboard asks again. */
const LIVE_POLL_MS = 15_000

/** The panel a widget shows, or null when this version does not know it. */
export function parseLivePanel(config: unknown): LivePanel | null {
  const panel = record(config).panel
  return LIVE_PANELS.find((p) => p === panel) ?? null
}

function record(value: unknown): Record<string, unknown> {
  return typeof value === 'object' && value !== null ? (value as Record<string, unknown>) : {}
}
const list = (value: unknown): unknown[] => (Array.isArray(value) ? value : [])
const text = (value: unknown): string => (typeof value === 'string' ? value : '')
const count = (value: unknown): number => (typeof value === 'number' && value > 0 ? value : 0)
/** Never a `javascript:` address. */
const webUrl = (value: unknown): string | null => (/^https?:\/\//i.test(text(value)) ? text(value) : null)

export function parseLive(raw: unknown): LiveData {
  const panels = record(record(raw).panels)
  const services = list(record(panels.services).services)
    .map(record)
    .filter((s) => text(s.name))
    .map(
      (s): LiveService => ({
        name: text(s.name),
        url: webUrl(s.url),
        status: s.status === 'up' || s.status === 'slow' ? s.status : 'down',
        ms: typeof s.ms === 'number' ? s.ms : null,
        icon: text(s.icon).startsWith('data:image/png;base64,') ? text(s.icon) : null,
      }),
    )
  return {
    services,
    minecraft: panels.minecraft ? parseMinecraft(record(panels.minecraft)) : null,
    jellyfin: panels.jellyfin ? parseJellyfin(record(panels.jellyfin)) : null,
  }
}

function parseMinecraft(m: Record<string, unknown>): LiveMinecraft {
  return {
    online: m.online === true,
    title: text(m.title),
    address: text(m.address),
    url: webUrl(m.url),
    playersOnline: count(m.playersOnline),
    playersMax: count(m.playersMax),
    players: list(m.players).map(text).filter(Boolean),
  }
}

function parseJellyfin(j: Record<string, unknown>): LiveJellyfin {
  return {
    online: j.online === true,
    url: webUrl(j.url),
    streams: list(j.streams)
      .map(record)
      .filter((s) => text(s.title))
      .map((s) => ({
        user: text(s.user),
        title: text(s.title),
        detail: text(s.detail),
        device: text(s.device),
        paused: s.paused === true,
        mode: s.mode === 'light' || s.mode === 'video' ? s.mode : 'direct',
        position: count(s.position),
        duration: count(s.duration),
      })),
  }
}

// One poll for every live widget on screen. It stops, and forgets what it
// read, when the last one leaves: the next person signed in on this tab
// must not see it.
const LOADING: LiveState = { status: 'loading' }
let state: LiveState = LOADING
let stop: (() => void) | null = null
const listeners = new Set<() => void>()

function start(): () => void {
  let stopped = false
  let asking = false
  const load = async () => {
    if (asking || document.visibilityState === 'hidden') return
    asking = true
    let next: LiveState
    try {
      next = { status: 'ready', data: parseLive(await apiRequest<unknown>('/live')) }
    } catch (error) {
      next = { status: 'failed', error }
    }
    asking = false
    if (stopped) return
    state = next
    listeners.forEach((notify) => notify())
  }
  const onVisible = () => void load()
  void load()
  const timer = window.setInterval(onVisible, LIVE_POLL_MS)
  document.addEventListener('visibilitychange', onVisible)
  return () => {
    stopped = true
    state = LOADING
    window.clearInterval(timer)
    document.removeEventListener('visibilitychange', onVisible)
  }
}

function subscribe(notify: () => void): () => void {
  listeners.add(notify)
  stop ??= start()
  return () => {
    listeners.delete(notify)
    if (listeners.size > 0) return
    stop?.()
    stop = null
  }
}

export function useLive(): LiveState {
  return useSyncExternalStore(subscribe, () => state)
}
