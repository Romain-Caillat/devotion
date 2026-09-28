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
 * is kept in the account's vault (store `live_docs`, per page) as a
 * *pending* copy until a REST push is answered (`liveSession.ts` tracks
 * which edits are confirmed).
 *
 * platform/work-offline — once confirmed, the copy stays as a *held*
 * copy (not pending): a page already opened on this device can then be
 * opened and edited offline (owner decision "corps d'une page"). Only
 * pending copies count as waiting, are replayed, and are merged into
 * the server's document on reconnect; a held copy is used only when
 * the server cannot be reached. A copy the server refuses for good
 * (page gone or no longer accessible, read-only device) is not dropped:
 * its text becomes a kept version (`offline/kept.ts`). Anything else is
 * kept locally and retried with backoff.
 */
import * as Y from 'yjs'
import { pushLiveState } from './api'
import { keepVersion, nameOf } from './offline/kept'
import { classifyRefusal, refusalCode, refusalParams } from './offline/refusal'
import { emitPendingChanged } from './offline/signal'
import type { Vault } from './offline/store'
import { awaitsCreate, onCreateSent } from './offline/outbox'

export type ContentSaveMode = 'none' | 'queue' | 'live'

/**
 * Where body edits go: nowhere on a read-only surface, the live
 * document when live editing runs, the save queue otherwise.
 */
export function contentSaveMode(opts: { collab: boolean; readOnly: boolean }): ContentSaveMode {
  if (opts.readOnly) return 'none'
  return opts.collab ? 'live' : 'queue'
}

/** One page's copy in the vault (`live_docs`, keyed by page id). */
export interface LiveDocRecord {
  /** The whole Yjs state (`Y.encodeStateAsUpdate`). */
  state: Uint8Array
  /** True while the server has not confirmed it: it waits to be sent. */
  pending: boolean
  /** When the pending copy was first written (ms), null once held. */
  since: number | null
  /** When this copy was last written (ms). */
  savedAt: number
}

let liveUser: string | null = null
/** Copies per account, in memory; the account's vault holds the durable
 *  copy (written through, in order). */
const docsByUser = new Map<string, Map<string, LiveDocRecord>>()
const vaults = new Map<string, Vault>()

function docs(): Map<string, LiveDocRecord> | null {
  if (!liveUser) return null
  let map = docsByUser.get(liveUser)
  if (!map) {
    map = new Map()
    docsByUser.set(liveUser, map)
  }
  return map
}

function logWriteError(err: unknown) {
  console.error('[offline] page body not stored', err)
}

function writeDoc(pageId: string, record: LiveDocRecord | null) {
  const map = docs()
  if (!map || !liveUser) return
  if (record) map.set(pageId, record)
  else map.delete(pageId)
  const vault = vaults.get(liveUser)
  if (!vault) return
  if (record) void vault.put('live_docs', pageId, record).catch(logWriteError)
  else void vault.delete('live_docs', pageId).catch(logWriteError)
}

/** Load an account's page copies from its vault (once per sign-in,
 *  before `setLiveBodyUser`). */
export async function hydrateLiveBody(userId: string, vault: Vault): Promise<void> {
  const records = await vault.list<LiveDocRecord>('live_docs')
  docsByUser.set(userId, new Map(records.map((r) => [r.id, r.value])))
  vaults.set(userId, vault)
}

/** Keep a copy of the document until the server has it. */
export function storeOfflineState(pageId: string, doc: Y.Doc): void {
  const map = docs()
  if (!map) return
  const now = Date.now()
  const previous = map.get(pageId)
  writeDoc(pageId, {
    state: Y.encodeStateAsUpdate(doc),
    pending: true,
    since: previous?.pending && previous.since !== null ? previous.since : now,
    savedAt: now,
  })
  emitPendingChanged()
}

/**
 * Keep what the editor holds as this page's held copy: the server has
 * it all, and the copy lets the page open (and be edited) offline.
 * A pending copy is never downgraded here.
 */
export function storeHeldState(pageId: string, doc: Y.Doc | Uint8Array): void {
  const map = docs()
  if (!map || map.get(pageId)?.pending) return
  writeDoc(pageId, {
    state: doc instanceof Uint8Array ? doc : Y.encodeStateAsUpdate(doc),
    pending: false,
    since: null,
    savedAt: Date.now(),
  })
}

/**
 * The copy of `pageId`'s document kept here: by default only a pending
 * one (edits the server may not have). `includeHeld` also returns the
 * held copy, for opening the page without the server.
 */
export function readOfflineState(
  pageId: string,
  opts: { includeHeld?: boolean } = {},
): Uint8Array | null {
  const record = docs()?.get(pageId)
  if (!record) return null
  if (!record.pending && !opts.includeHeld) return null
  return record.state
}

/** The server confirmed everything `update` holds: what was pending
 *  becomes the held copy (an editor that took edits during the push
 *  stores them again as pending, see `LiveSession.confirm`). */
function confirmOfflineState(pageId: string, update: Uint8Array): void {
  if (!docs()) return
  writeDoc(pageId, { state: update, pending: false, since: null, savedAt: Date.now() })
  emitPendingChanged()
}

/** Drop this page's copy entirely (the page is gone, its text kept). */
export function clearOfflineState(pageId: string): void {
  if (!docs()?.has(pageId)) return
  writeDoc(pageId, null)
  emitPendingChanged()
}

/** platform/work-offline — drop the held (never the pending) copies of
 *  the pages `which` names: gone from the server, or their database now
 *  says "never stored", or everything when `which` is omitted ("clear data kept on this device"). An editor open on one keeps its document. */
export function dropHeldCopies(which: (pageId: string) => boolean = () => true): void {
  const map = docs()
  if (!map) return
  for (const [pageId, record] of [...map]) {
    if (!record.pending && which(pageId)) writeDoc(pageId, null)
  }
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
  // A page created on this device that the server does not have yet:
  // its body waits here until the outbox created it.
  if (awaitsCreate(pageId)) {
    storeOfflineState(pageId, doc)
    return false
  }
  if (opts.keepalive && update.byteLength > KEEPALIVE_LIMIT) {
    storeOfflineState(pageId, doc)
    return false
  }
  try {
    await pushLiveState(pageId, update, opts)
    confirmOfflineState(pageId, update)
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
  const map = docs()
  if (!map) return
  const waiting = [...map].filter(([, r]) => r.pending).map(([pageId]) => pageId)
  await Promise.all(
    waiting.map(async (pageId) => {
      if (livePages.has(pageId) || awaitsCreate(pageId)) return
      const update = readOfflineState(pageId)
      if (!update) return
      try {
        await pushLiveState(pageId, update)
        confirmOfflineState(pageId, update)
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
 *  though the socket delivers every edit. Held copies never count. */
export function listOfflineStates(opts: { includeOpen?: boolean } = {}): { pageId: string; at: number }[] {
  const out: { pageId: string; at: number }[] = []
  for (const [pageId, r] of docs() ?? []) {
    if (!r.pending) continue
    if (!opts.includeOpen && livePages.has(pageId)) continue
    out.push({ pageId, at: r.since ?? r.savedAt })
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
  docsByUser.clear()
  vaults.clear()
  livePages.clear()
  if (replayTimer) clearTimeout(replayTimer)
  replayTimer = null
  replayDelay = 2_000
}

// A page created on this device reached the server: its body follows.
onCreateSent((id) => {
  if (readOfflineState(id)) replayNow()
})

if (typeof window !== 'undefined') {
  window.addEventListener('online', () => void replayOfflineStates())
}
