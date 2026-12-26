import { useCallback, useSyncExternalStore } from 'react'
import { ApiError, apiRequest, apiStream } from './api'
import { parseSseChunk } from './llm'

/**
 * plugins/declare-capabilities — panels brought by a service outside
 * Devotion (administrators only; protocol: `docs/plugins.md`). A plugin
 * sends data, never code: every part is checked here, an unknown or
 * broken one is left out, and texts are drawn as text.
 */

/** The same text for everyone, or one per language (English is the fallback). */
export type PluginText = string | { en: string; fr?: string }

export interface PluginManifest {
  protocol: number
  id: string
  name: PluginText
  description: PluginText
  panels: { id: string; title: PluginText }[]
  actions: { id: string; label: PluginText }[]
}

export interface Plugin {
  id: string
  url: string
  /** What an administrator approved; null before that. */
  manifest: PluginManifest | null
}

export interface PluginOffer {
  manifest: PluginManifest
  approved: boolean
}

const TONES = ['good', 'bad', 'neutral', 'off'] as const
const ICONS = ['rotate-left', 'rotate-right', 'tap', 'left', 'right', 'up', 'down', 'download'] as const
export type PluginIcon = (typeof ICONS)[number]

/** What a control sends back: the declared action, and which setting. */
interface Bound {
  action: string
  key: string | null
  label: PluginText
}

export type PluginPart =
  | { type: 'status'; tone: (typeof TONES)[number]; text: PluginText }
  | { type: 'image'; src: string; alt: PluginText }
  | { type: 'stats'; items: { label: PluginText; value: string }[] }
  | { type: 'log'; label: PluginText; lines: string[] }
  | { type: 'section'; title: PluginText; items: PluginPart[] }
  | { type: 'buttons'; action: string; key: string | null; items: { label: PluginText; icon: PluginIcon | null; value: unknown }[] }
  | ({ type: 'dial'; src: string; alt: PluginText; scale: { level: number; step: number } | null } & Bound)
  | ({ type: 'slider'; min: number; max: number; value: number } & Bound)
  | ({ type: 'toggle'; value: boolean } & Bound)
  | ({ type: 'text'; value: string } & Bound)
  | ({ type: 'color'; value: string } & Bound)
  | ({ type: 'select'; value: string; options: { value: string; label: PluginText }[] } & Bound)
  | ({ type: 'order'; items: { id: string; label: PluginText; on: boolean }[] } & Bound)

const record = (v: unknown): Record<string, unknown> =>
  typeof v === 'object' && v !== null && !Array.isArray(v) ? (v as Record<string, unknown>) : {}
const list = (v: unknown): Record<string, unknown>[] => (Array.isArray(v) ? v.slice(0, 200).map(record) : [])

function text(v: unknown): PluginText | null {
  if (typeof v === 'string') return v
  const { en, fr } = record(v)
  if (typeof en !== 'string') return null
  return typeof fr === 'string' ? { en, fr } : { en }
}

/** Every item with its text, or none that lacks one. */
function labelled<T>(v: unknown, make: (item: Record<string, unknown>, label: PluginText) => T | null): T[] {
  return list(v).flatMap((item) => {
    const label = text(item.label)
    const made = label === null ? null : make(item, label)
    return made === null ? [] : [made]
  })
}

/** Only pictures carried in the answer itself: an address would tell the
 *  outside who is looking. In an `<img>`, an SVG runs no script and loads
 *  nothing. */
const PICTURE = /^data:image\/(svg\+xml|png|jpeg|webp);base64,[A-Za-z0-9+/=]+$/

const picture = (v: unknown): v is string => typeof v === 'string' && PICTURE.test(v)

function parsePart(raw: Record<string, unknown>, depth: number): PluginPart | null {
  const label = text(raw.label)
  switch (raw.type) {
    case 'status': {
      const said = text(raw.text)
      return said === null ? null : { type: 'status', tone: TONES.find((x) => x === raw.tone) ?? 'neutral', text: said }
    }
    case 'image':
      return picture(raw.src) ? { type: 'image', src: raw.src, alt: text(raw.alt) ?? '' } : null
    case 'stats':
      return {
        type: 'stats',
        items: labelled(raw.items, (i, l) => ({ label: l, value: String(i.value ?? '') })),
      }
    case 'log':
      return {
        type: 'log',
        label: label ?? '',
        lines: Array.isArray(raw.lines) ? raw.lines.filter((l) => typeof l === 'string').slice(-200) : [],
      }
    case 'section': {
      const title = text(raw.title)
      return title === null || depth > 0 ? null : { type: 'section', title, items: parseParts(raw.items, depth + 1) }
    }
  }
  if (typeof raw.action !== 'string') return null
  const action = raw.action
  const key = typeof raw.key === 'string' ? raw.key : null
  if (raw.type === 'buttons') {
    const items = labelled(raw.items, (i, l) => ({
      label: l,
      icon: ICONS.find((x) => x === i.icon) ?? null,
      value: i.value ?? null,
    }))
    return { type: 'buttons', action, key, items }
  }
  if (label === null) return null
  const bound = { action, key, label }
  const { value, min, max } = raw
  switch (raw.type) {
    case 'dial': {
      const { level, step } = raw
      const scale =
        typeof level === 'number' && level >= 0 && level <= 1 && typeof step === 'number' && step >= 0.001 && step <= 1
          ? { level, step }
          : null
      return picture(raw.src) ? { type: 'dial', ...bound, src: raw.src, alt: text(raw.alt) ?? '', scale } : null
    }
    case 'slider':
      return typeof value === 'number' && typeof min === 'number' && typeof max === 'number' && min < max
        ? { type: 'slider', ...bound, value, min, max }
        : null
    case 'toggle':
      return typeof value === 'boolean' ? { type: 'toggle', ...bound, value } : null
    case 'text':
      return typeof value === 'string' ? { type: 'text', ...bound, value } : null
    case 'color':
      return typeof value === 'string' && /^#[0-9a-f]{6}$/.test(value) ? { type: 'color', ...bound, value } : null
    case 'select': {
      const options = labelled(raw.options, (o, l) => (typeof o.value === 'string' ? { value: o.value, label: l } : null))
      return typeof value === 'string' && options.length > 0 ? { type: 'select', ...bound, value, options } : null
    }
    case 'order':
      return {
        type: 'order',
        ...bound,
        items: labelled(raw.items, (i, l) => (typeof i.id === 'string' ? { id: i.id, label: l, on: i.on === true } : null)),
      }
    default:
      return null
  }
}

function parseParts(raw: unknown, depth = 0): PluginPart[] {
  return list(raw).flatMap((p) => parsePart(p, depth) ?? [])
}

export function parsePanels(state: unknown): Record<string, PluginPart[]> {
  const panels = Object.entries(record(record(state).panels)).slice(0, 32)
  return Object.fromEntries(panels.map(([id, parts]) => [id, parseParts(parts)]))
}

/** A plugin widget's config, or null when it is not one. */
export function parsePluginConfig(config: unknown): { plugin: string; panel: string } | null {
  const { plugin, panel } = record(config)
  return typeof plugin === 'string' && typeof panel === 'string' ? { plugin, panel } : null
}

export function pluginText(value: PluginText, language: string): string {
  if (typeof value === 'string') return value
  return (language.startsWith('fr') && value.fr) || value.en
}

export function listPlugins(): Promise<Plugin[]> {
  return apiRequest<Plugin[]>('/plugins')
}

export function addPlugin(input: { url: string; token: string; certificate?: string }): Promise<Plugin> {
  return apiRequest<Plugin>('/plugins', { method: 'POST', body: { ...input } })
}

export function removePlugin(id: string): Promise<void> {
  return apiRequest<void>(`/plugins/${id}`, { method: 'DELETE' })
}

export function getPluginOffer(id: string): Promise<PluginOffer> {
  return apiRequest<PluginOffer>(`/plugins/${id}/offer`)
}

/** `manifest` as it was shown: the server refuses if the plugin offers another by now. */
export function approvePlugin(id: string, manifest: PluginManifest): Promise<Plugin> {
  return apiRequest<Plugin>(`/plugins/${id}/approve`, { method: 'POST', body: { manifest } })
}

/** Null when done, else why the plugin refused, in its own words. */
export async function runPluginAction(
  id: string,
  call: { action: string; key: string | null; value: unknown },
): Promise<PluginText | null> {
  const { refused } = await apiRequest<{ refused: unknown }>(`/plugins/${id}/action`, { method: 'POST', body: { ...call } })
  return text(refused)
}

export type PluginState =
  | { status: 'loading' }
  | { status: 'ready'; panels: Record<string, PluginPart[]> }
  | { status: 'failed'; error: unknown }

const LOADING: PluginState = { status: 'loading' }
const RETRY_MS = 5000

interface Watched {
  state: PluginState
  listeners: Set<() => void>
  stop: () => void
}

// One stream per plugin, shared by its panels on screen. It stops, and
// what it said is forgotten, when the last one leaves.
const watched = new Map<string, Watched>()

function watch(id: string): Watched {
  const abort = new AbortController()
  let wake = () => {}
  const me: Watched = {
    state: LOADING,
    listeners: new Set(),
    stop: () => {
      abort.abort()
      document.removeEventListener('visibilitychange', onVisibility)
      wake()
    },
  }
  const set = (state: PluginState) => {
    if (abort.signal.aborted) return
    me.state = state
    me.listeners.forEach((notify) => notify())
  }
  let reading = new AbortController()
  const hidden = () => document.visibilityState === 'hidden'
  // A hidden tab reads nothing: it would keep a stream open for nobody.
  const onVisibility = () => {
    if (hidden()) reading.abort()
    else wake()
  }
  document.addEventListener('visibilitychange', onVisibility)
  const pause = (ms: number | null) =>
    new Promise<void>((resolve) => {
      const timer = ms === null ? undefined : window.setTimeout(resolve, ms)
      wake = () => {
        window.clearTimeout(timer)
        resolve()
      }
    })

  const read = async () => {
    reading = new AbortController()
    const response = await apiStream(`/plugins/${id}/events`, { signal: reading.signal })
    const reader = response.body?.getReader()
    if (!reader) return
    const decoder = new TextDecoder()
    let buffer = ''
    try {
      for (;;) {
        const { done, value } = await reader.read()
        if (done || abort.signal.aborted) return
        const { events, rest } = parseSseChunk(buffer + decoder.decode(value, { stream: true }))
        buffer = rest
        for (const e of events) {
          if (e.type === 'other' && e.event === 'state') set({ status: 'ready', panels: parsePanels(e.data) })
        }
      }
    } finally {
      reader.cancel().catch(() => {})
    }
  }

  void (async () => {
    while (!abort.signal.aborted) {
      if (hidden()) {
        await pause(null)
        continue
      }
      let wait = 0 // the server ends a stream now and then: open the next at once
      const started = Date.now()
      try {
        await read()
      } catch (error) {
        if (!reading.signal.aborted) set({ status: 'failed', error })
        wait = RETRY_MS
      }
      if (Date.now() - started < RETRY_MS) wait = RETRY_MS
      if (!abort.signal.aborted && !hidden()) await pause(wait)
    }
  })()
  const stop = me.stop
  me.stop = () => {
    stop()
    reading.abort()
  }
  return me
}

export function usePluginState(id: string): PluginState {
  const subscribe = useCallback(
    (notify: () => void) => {
      let me = watched.get(id)
      if (!me) {
        me = watch(id)
        watched.set(id, me)
      }
      const mine = me
      mine.listeners.add(notify)
      return () => {
        mine.listeners.delete(notify)
        if (mine.listeners.size > 0) return
        mine.stop()
        watched.delete(id)
      }
    },
    [id],
  )
  return useSyncExternalStore(subscribe, () => watched.get(id)?.state ?? LOADING)
}

/** The plugin is there but closed until an administrator looks at it. */
export function needsApproval(error: unknown): boolean {
  return error instanceof ApiError && (error.code === 'PLUGIN_CHANGED' || error.code === 'PLUGIN_NOT_APPROVED')
}
