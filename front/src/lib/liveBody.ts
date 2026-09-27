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
 */
import * as Y from 'yjs'
import { pushLiveState, type ApiError } from './api'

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
let liveUser: string | null = null

function keyOf(pageId: string): string | null {
  return liveUser ? `${PREFIX}${liveUser}:${pageId}` : null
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
  } catch {
    // Quota or blocked storage: the socket still resends on reconnect;
    // only the survive-a-closed-tab guarantee is lost.
  }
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
}

/** A refusal that will not change on retry: the page is gone, or no
 *  longer writable. Auth expiry, timeouts and rate limits are retried. */
function isPermanent(err: unknown): boolean {
  const status = (err as Partial<ApiError> | null)?.status
  // 413 (too large) is not the page being gone: keep the copy.
  return typeof status === 'number' && status >= 400 && status < 500 && ![401, 408, 413, 429].includes(status)
}

/** Browsers refuse `keepalive` bodies past ~64 KB. */
const KEEPALIVE_LIMIT = 60_000

/**
 * Have the server store everything `doc` holds. Resolves true once it
 * has; false when it could not be reached (the document is then kept
 * locally and sent later) or refused it for good (nothing is kept).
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
    if (isPermanent(err)) clearOfflineState(pageId)
    else storeOfflineState(pageId, doc)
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
  let keys: string[] = []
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
      } catch (err) {
        if (isPermanent(err)) clearOfflineState(pageId)
      }
    }),
  )
}

/** True when this device holds page bodies of the signed-in user that
 *  the server has not confirmed yet. Pages open in an editor are left
 *  out: their copy lasts while they are open even though the socket
 *  delivers every edit, and the editor stores it one last time as the
 *  page goes away. */
export function hasOfflineStates(): boolean {
  if (!liveUser) return false
  const prefix = `${PREFIX}${liveUser}:`
  try {
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i)
      if (k?.startsWith(prefix) && !livePages.has(k.slice(prefix.length))) return true
    }
  } catch {
    // Storage blocked: nothing kept here.
  }
  return false
}

/** Scope the local copies to the signed-in user and send their leftovers. */
export function setLiveBodyUser(id: string | null): void {
  if (id === liveUser) return
  liveUser = id
  if (id) void replayOfflineStates()
}

/** Test-only. */
export function resetLiveBodyForTests(): void {
  liveUser = null
  livePages.clear()
}

if (typeof window !== 'undefined') {
  window.addEventListener('online', () => void replayOfflineStates())
}
