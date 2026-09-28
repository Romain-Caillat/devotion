/**
 * editor/anchor-live-editing-server-side — how a page body reaches the
 * server.
 *
 * The server holds the reference copy of a body edited live (a Yjs
 * document) and derives the stored body from it. So while the live
 * editor runs, the body never goes through the REST autosave
 * (`saveQueue`): it travels as Yjs updates, over the socket, or over
 * REST (`pushLiveState`) when the editor needs it stored now. Sending
 * the same body both ways would give the server two different sets of
 * edits for the same text, and it would be doubled. Titles are not
 * part of the document and keep the save queue.
 *
 * Edits made while disconnected live in the editor's document and are
 * sent when the socket comes back. So that they also survive a tab
 * closed offline, or a socket that died without noticing, the document
 * is mirrored in localStorage (per user, per page) until a REST push is
 * answered (`liveSession.ts` tracks which edits are confirmed).
 *
 * platform/work-offline — a copy the server refuses for good (page gone
 * or no longer accessible, read-only device) is not dropped: its text
 * becomes a kept version (`offline/kept.ts`). Anything else is kept
 * locally and retried with backoff.
 */
import * as Y from 'yjs'
import { pushLiveState } from './api'
import { keepVersion, nameOf } from './offline/kept'
import { classifyRefusal, refusalCode, refusalParams } from './offline/refusal'
import { emitPendingChanged } from './offline/signal'

export type ContentSaveMode = 'none' | 'queue' | 'live'

/**
 * Where body edits go: nowhere on a read-only surface, the live
 * document when live editing runs, the save queue otherwise.
 */
export function contentSaveMode(opts: { collab: boolean; readOnly: boolean }): ContentSaveMode {
  if (opts.readOnly) return 'none'
  return opts.collab ? 'live' : 'queue'
}

const PREFIX = 'devotion:live-doc:'
/** When each stored copy was first written: `{pageId: ms}` per user. */
const SINCE_PREFIX = 'devotion:live-doc-since:'
let liveUser: string | null = null

function keyOf(pageId: string): string | null {
  return liveUser ? `${PREFIX}${liveUser}:${pageId}` : null
}

function readSince(): Record<string, number> {
  if (!liveUser) return {}
  try {
    return JSON.parse(localStorage.getItem(`${SINCE_PREFIX}${liveUser}`) ?? '{}') as Record<string, number>
  } catch {
    return {}
  }
}

function writeSince(pageId: string, at: number | null) {
  if (!liveUser) return
  const since = readSince()
  if (at === null) {
    if (!(pageId in since)) return
    delete since[pageId]
  } else {
    if (pageId in since) return
    since[pageId] = at
  }
  try {
    const k = `${SINCE_PREFIX}${liveUser}`
    if (Object.keys(since).length === 0) localStorage.removeItem(k)
    else localStorage.setItem(k, JSON.stringify(since))
  } catch {
    // Only the "since when" of the pending list is lost.
  }
}

function toBase64(bytes: Uint8Array): string {
  let s = ''
  for (let i = 0; i < bytes.length; i += 0x8000) {
    s += String.fromCharCode(...bytes.subarray(i, i + 0x8000))
  }
  return btoa(s)
}

function fromBase64(text: string): Uint8Array {
  const s = atob(text)
  const out = new Uint8Array(s.length)
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i)
  return out
}

/** Keep a copy of the document until the server has it. */
export function storeOfflineState(pageId: string, doc: Y.Doc): void {
  const k = keyOf(pageId)
  if (!k) return
  try {
    localStorage.setItem(k, toBase64(Y.encodeStateAsUpdate(doc)))
    writeSince(pageId, Date.now())
  } catch {
    // Quota or blocked storage: the socket still resends on reconnect;
    // only the survive-a-closed-tab guarantee is lost.
  }
  emitPendingChanged()
}

export function readOfflineState(pageId: string): Uint8Array | null {
  const k = keyOf(pageId)
  if (!k) return null
  try {
    const stored = localStorage.getItem(k)
    return stored ? fromBase64(stored) : null
  } catch {
    return null
  }
}

export function clearOfflineState(pageId: string): void {
  const k = keyOf(pageId)
  if (!k) return
  try {
    localStorage.removeItem(k)
  } catch {
    // ignore
  }
  writeSince(pageId, null)
  emitPendingChanged()
}

/** 413 (too large) is not the page being gone: keep the copy, retry. */
const refusal = (err: unknown) => classifyRefusal(err, { alsoRetry: [413] })

type SlateNode = { text: string; [mark: string]: unknown } | { children: SlateNode[]; [k: string]: unknown }

/** The editor's value held by a Yjs state (Plate stores it in the
 *  `content` XmlText: one embedded XmlText per element, its attributes
 *  being the element's props; text runs carry their marks). */
export function stateToValue(update: Uint8Array): SlateNode[] {
  const doc = new Y.Doc()
  Y.applyUpdate(doc, update)
  const toNodes = (xt: Y.XmlText): SlateNode[] =>
    (xt.toDelta() as { insert: unknown; attributes?: Record<string, unknown> }[]).map((op) =>
      op.insert instanceof Y.XmlText
        ? { ...op.insert.getAttributes(), children: withText(toNodes(op.insert)) }
        : { ...(op.attributes ?? {}), text: String(op.insert) },
    )
  const withText = (nodes: SlateNode[]) => (nodes.length > 0 ? nodes : [{ text: '' }])
  const value = toNodes(doc.get('content', Y.XmlText))
  doc.destroy()
  return value
}

/** Keep a refused body as a kept version. True once kept. */
function keepRefused(pageId: string, update: Uint8Array, err: unknown): boolean {
  let value: SlateNode[]
  try {
    value = stateToValue(update)
  } catch {
    return false
  }
  return keepVersion({
    kind: 'body',
    target: pageId,
    title: nameOf(pageId),
    value,
    code: refusalCode(err),
    params: refusalParams(err),
  })
}

let replayTimer: ReturnType<typeof setTimeout> | null = null
let replayDelay = 2_000
const MAX_REPLAY_DELAY = 60_000

/** A copy could not be sent for now: send it again later, backing off. */
function scheduleReplay() {
  if (replayTimer || typeof window === 'undefined') return
  replayTimer = setTimeout(() => {
    replayTimer = null
    void replayOfflineStates()
  }, replayDelay)
  replayDelay = Math.min(replayDelay * 2, MAX_REPLAY_DELAY)
}

/** The server answers again: send what waits now. */
export function replayNow(): void {
  if (replayTimer) clearTimeout(replayTimer)
  replayTimer = null
  replayDelay = 2_000
  void replayOfflineStates()
}

/** Browsers refuse `keepalive` bodies past ~64 KB. */
const KEEPALIVE_LIMIT = 60_000

/**
 * Have the server store everything `doc` holds. Resolves true once it
 * has; false when it could not be reached (the document is then kept
 * locally and sent later) or refused it for good (its text becomes a
 * kept version).
 */
export async function pushState(
  pageId: string,
  doc: Y.Doc,
  opts: { keepalive?: boolean } = {},
): Promise<boolean> {
  const update = Y.encodeStateAsUpdate(doc)
  if (opts.keepalive && update.byteLength > KEEPALIVE_LIMIT) {
    storeOfflineState(pageId, doc)
    return false
  }
  try {
    await pushLiveState(pageId, update, opts)
    clearOfflineState(pageId)
    return true
  } catch (err) {
    if (refusal(err) === 'keep' && keepRefused(pageId, update, err)) {
      clearOfflineState(pageId)
    } else {
      storeOfflineState(pageId, doc)
      // An open editor resends on its own; a closed page needs a replay.
      if (!livePages.has(pageId)) scheduleReplay()
    }
    return false
  }
}

/** Pages with an editor open: that editor owns their local copy. */
const livePages = new Map<string, number>()

/** An editor is open on `pageId`; call the result when it closes. */
export function markPageLive(pageId: string): () => void {
  livePages.set(pageId, (livePages.get(pageId) ?? 0) + 1)
  let done = false
  return () => {
    if (done) return
    done = true
    const n = (livePages.get(pageId) ?? 1) - 1
    if (n > 0) livePages.set(pageId, n)
    else livePages.delete(pageId)
  }
}

/** Send every document a previous session could not deliver. Pages
 *  open in an editor are left to it: clearing their copy here could
 *  drop edits typed while the push was in flight. */
export async function replayOfflineStates(): Promise<void> {
  if (!liveUser) return
  const prefix = `${PREFIX}${liveUser}:`
  const keys: string[] = []
  try {
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i)
      if (k?.startsWith(prefix)) keys.push(k)
    }
  } catch {
    return
  }
  await Promise.all(
    keys.map(async (k) => {
      const pageId = k.slice(prefix.length)
      if (livePages.has(pageId)) return
      const update = readOfflineState(pageId)
      if (!update) return
      try {
        await pushLiveState(pageId, update)
        clearOfflineState(pageId)
        replayDelay = 2_000
      } catch (err) {
        if (refusal(err) === 'keep' && keepRefused(pageId, update, err)) clearOfflineState(pageId)
        else scheduleReplay()
      }
    }),
  )
}

/** Page bodies waiting for the server, with when they were first kept
 *  here. Pages open in an editor are left out unless `includeOpen`:
 *  while online, their copy lasts until the editor confirms it even
 *  though the socket delivers every edit. */
export function listOfflineStates(opts: { includeOpen?: boolean } = {}): { pageId: string; at: number }[] {
  if (!liveUser) return []
  const prefix = `${PREFIX}${liveUser}:`
  const since = readSince()
  const out: { pageId: string; at: number }[] = []
  try {
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i)
      if (!k?.startsWith(prefix)) continue
      const pageId = k.slice(prefix.length)
      if (!opts.includeOpen && livePages.has(pageId)) continue
      out.push({ pageId, at: since[pageId] ?? Date.now() })
    }
  } catch {
    // Storage blocked: nothing kept here.
  }
  return out
}

/** True when this device holds page bodies of the signed-in user that
 *  the server has not confirmed yet. Pages open in an editor are left
 *  out: their copy lasts while they are open even though the socket
 *  delivers every edit, and the editor stores it one last time as the
 *  page goes away. */
export function hasOfflineStates(): boolean {
  return listOfflineStates().length > 0
}

/** Scope the local copies to the signed-in user and send their leftovers. */
export function setLiveBodyUser(id: string | null): void {
  if (id === liveUser) return
  liveUser = id
  if (replayTimer) clearTimeout(replayTimer)
  replayTimer = null
  replayDelay = 2_000
  emitPendingChanged()
  if (id) void replayOfflineStates()
}

/** Test-only. */
export function resetLiveBodyForTests(): void {
  liveUser = null
  livePages.clear()
  if (replayTimer) clearTimeout(replayTimer)
  replayTimer = null
  replayDelay = 2_000
}

if (typeof window !== 'undefined') {
  window.addEventListener('online', () => void replayOfflineStates())
}
