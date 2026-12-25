import { useSyncExternalStore } from 'react'
import { apiRequest } from './api'

/**
 * dashboards/live-widgets — the operator's live collector, read through
 * `GET /api/live` (administrators only). The answer comes from outside
 * Devotion: every value is checked here and drawn as text.
 */

/** Mirrors `LIVE_PANELS` in `widget_service.rs`. */
export const LIVE_PANELS = [
  'services',
  'minecraft',
  'jellyfin',
  'netbird',
  'downloads',
  'music',
  'deploys',
  'server',
] as const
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

export interface LiveNetbird {
  online: boolean
  url: string | null
  people: { name: string; devices: string[] }[]
  servers: number
  serversDown: string[]
}

const DOWNLOAD_STATES = ['stuck', 'downloading', 'importing', 'waiting'] as const

export interface LiveDownload {
  title: string
  detail: string
  state: (typeof DOWNLOAD_STATES)[number]
  percent: number
  /** Seconds; 0 when unknown. */
  left: number
}

export interface LiveDownloads {
  apps: { name: string; url: string | null; online: boolean }[]
  /** Requests to approve; 0 when the collector does not read them. */
  requests: number
  total: number
  stuck: number
  items: LiveDownload[]
}

export interface LiveMusic {
  online: boolean
  url: string | null
  waiting: number
  current: { title: string; artist: string }[]
  /** `rest`: seconds before this way out is used again, 0 when ready. */
  exits: { name: string; rest: number }[]
}

const DEPLOY_STATES = ['ok', 'failed', 'deferred', 'drift'] as const

export interface LiveDeploy {
  name: string
  state: (typeof DEPLOY_STATES)[number] | 'unknown'
  commit: string
  subject: string
  url: string | null
  /** Milliseconds; 0 when unknown. */
  at: number
}

export interface LiveServer {
  /** Seconds. */
  uptime: number
  cpu: number
  cores: number
  memory: { used: number; total: number }
  ioWait: number
  disks: { name: 'media' | 'system'; used: number; total: number; healthy: boolean }[]
  guests: { name: string; running: boolean }[]
}

export interface LiveData {
  services: LiveService[]
  /** null when the collector does not send this panel. */
  minecraft: LiveMinecraft | null
  jellyfin: LiveJellyfin | null
  netbird: LiveNetbird | null
  downloads: LiveDownloads | null
  music: LiveMusic | null
  deploys: LiveDeploy[] | null
  server: LiveServer | null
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
  const panel = <T>(value: unknown, parse: (raw: Record<string, unknown>) => T): T | null =>
    value ? parse(record(value)) : null
  return {
    services,
    minecraft: panel(panels.minecraft, parseMinecraft),
    jellyfin: panel(panels.jellyfin, parseJellyfin),
    netbird: panel(panels.netbird, parseNetbird),
    downloads: panel(panels.downloads, parseDownloads),
    music: panel(panels.music, parseMusic),
    deploys: panel(panels.deploys, parseDeploys),
    server: panel(panels.server, parseServer),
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

const records = (value: unknown) => list(value).map(record)
const named = (value: unknown) => records(value).filter((r) => text(r.name))
const percent = (value: unknown) => Math.min(100, count(value))

function parseNetbird(n: Record<string, unknown>): LiveNetbird {
  return {
    online: n.online === true,
    url: webUrl(n.url),
    people: named(n.people).map((p) => ({ name: text(p.name), devices: list(p.devices).map(text).filter(Boolean) })),
    servers: count(n.servers),
    serversDown: list(n.serversDown).map(text).filter(Boolean),
  }
}

function parseDownloads(d: Record<string, unknown>): LiveDownloads {
  return {
    apps: named(d.apps).map((a) => ({ name: text(a.name), url: webUrl(a.url), online: a.online === true })),
    requests: count(d.requests),
    total: count(d.total),
    stuck: count(d.stuck),
    items: records(d.items)
      .filter((i) => text(i.title))
      .map((i) => ({
        title: text(i.title),
        detail: text(i.detail),
        state: DOWNLOAD_STATES.find((s) => s === i.state) ?? 'waiting',
        percent: percent(i.percent),
        left: count(i.left),
      })),
  }
}

function parseMusic(m: Record<string, unknown>): LiveMusic {
  return {
    online: m.online === true,
    url: webUrl(m.url),
    waiting: count(m.waiting),
    current: records(m.current)
      .filter((c) => text(c.title))
      .map((c) => ({ title: text(c.title), artist: text(c.artist) })),
    exits: named(m.exits).map((e) => ({ name: text(e.name), rest: count(e.rest) })),
  }
}

function parseDeploys(d: Record<string, unknown>): LiveDeploy[] {
  return named(d.deploys).map((p) => ({
    name: text(p.name),
    state: DEPLOY_STATES.find((s) => s === p.state) ?? 'unknown',
    commit: text(p.commit),
    subject: text(p.subject),
    url: webUrl(p.url),
    at: count(p.at),
  }))
}

function parseServer(s: Record<string, unknown>): LiveServer {
  const memory = record(s.memory)
  return {
    uptime: count(s.uptime),
    cpu: percent(s.cpu),
    cores: count(s.cores),
    memory: { used: count(memory.used), total: count(memory.total) },
    ioWait: percent(s.ioWait),
    disks: records(s.disks).flatMap((d) =>
      d.name === 'media' || d.name === 'system'
        ? [{ name: d.name, used: count(d.used), total: count(d.total), healthy: d.healthy === true }]
        : [],
    ),
    guests: named(s.guests).map((g) => ({ name: text(g.name), running: g.running === true })),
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
