/**
 * editor/never-lose-a-pending-edit — the one place page titles and
 * bodies are saved from.
 *
 * - Edits are debounced per block + field, but the timer lives here,
 *   not in a component: leaving a page never cancels a pending save,
 *   and callers flush on unmount to send it right away.
 * - Every unsaved edit is mirrored in the account's vault (per user, since a
 *   household shares a browser) until the server confirms it. Closing
 *   the tab fires a best-effort `keepalive` request; whatever did not
 *   make it is replayed at the next sign-in or when the network returns.
 * - Every edit carries the value it started from (`base`). A title
 *   follows the cell rule (owner decision "cellule ou titre"): the last
 *   one sent wins, and a server title it overwrote although it was not
 *   made on it comes back as `superseded` and becomes a kept version.
 *   A body replayed on a page the server moved on is not sent: the
 *   user is offered to restore their version instead.
 * - A page created on this device and still waiting for the server
 *   (outbox create) gets nothing until its create went through.
 * - platform/work-offline — nothing is dropped: an edit the server
 *   refuses for good (page gone or no longer accessible, invalid,
 *   read-only device) becomes a kept version (`offline/kept.ts`);
 *   anything else is retried with backoff.
 */
import { toast } from 'sonner'
import { i18n } from '@/i18n'
import { fetchPage, replayTitle, updateBlock } from './api'
import type { Block } from './types'
import { addKept, keepVersion, nameOf, removeKept, type KeptKind } from './offline/kept'
import { classifyRefusal, refusalCode, refusalParams } from './offline/refusal'
import { emitPendingChanged } from './offline/signal'
import type { Vault } from './offline/store'
import { awaitsCreate, onCreateSent } from './offline/outbox'
import { setPendingTitleSource } from './offline/overlay'

export type SaveField = 'title' | 'content'
export type SaveState = 'idle' | 'saving' | 'saved' | 'retrying' | 'error'

export interface PendingEdit {
  blockId: string
  field: SaveField
  value: unknown
  /** Serialized server value this edit was made on top of. */
  base: string
  at: number
}

interface QueueOptions {
  delay?: number
  /** Called with the server's copy once this block + field is saved. */
  onSaved?: (block: Block, sentValue: unknown) => void
  /** Called when the server refuses the edit for good (4xx); the edit
   *  itself is kept as a kept version, never dropped. */
  onRejected?: (error: unknown) => void
}

export interface SaveSnapshot {
  state: SaveState
  lastSavedAt: number | null
}

const DEFAULT_DELAY = 500
const MAX_RETRY_DELAY = 60_000

type Key = string
const keyOf = (blockId: string, field: SaveField): Key => `${blockId}:${field}`

/** JSON with object keys sorted: PostgreSQL's JSONB reorders keys, so
 *  what the server sends back must compare equal to what was sent. */
function stableStringify(value: unknown): string {
  return JSON.stringify(value, (_key, v: unknown) =>
    v && typeof v === 'object' && !Array.isArray(v)
      ? Object.fromEntries(Object.entries(v as Record<string, unknown>).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)))
      : v,
  )
}

/** Canonical form used to compare values across devices and reloads. */
export function serializeField(field: SaveField, value: unknown): string {
  return stableStringify(value ?? (field === 'content' ? [] : ''))
}

/** The title an edit was made on, as the server compares it (the
 *  stored base is its serialized form). */
function baseTitle(base: string): string | undefined {
  try {
    const v = JSON.parse(base) as unknown
    return typeof v === 'string' ? v : undefined
  } catch {
    return undefined
  }
}

let userId: string | null = null
/** Bumped when the signed-in account changes: a request still in flight
 *  for the previous account must not re-enter the next one's queue. */
let generation = 0
const pending = new Map<Key, PendingEdit>()
const inflight = new Map<Key, { edit: PendingEdit; done: Promise<void> }>()
const timers = new Map<Key, ReturnType<typeof setTimeout>>()
const callbacks = new Map<Key, QueueOptions>()
let failing = false
let rejected = false
let lastSavedAt: number | null = null
let retryTimer: ReturnType<typeof setTimeout> | null = null
let retryDelay = 2_000
let snapshot: SaveSnapshot = { state: 'idle', lastSavedAt: null }
const listeners = new Set<() => void>()

function computeState(): SaveState {
  if (inflight.size > 0) return 'saving'
  if (pending.size > 0) return failing ? 'retrying' : 'saving'
  if (rejected) return 'error'
  return lastSavedAt ? 'saved' : 'idle'
}

function notify() {
  const state = computeState()
  if (state !== snapshot.state || lastSavedAt !== snapshot.lastSavedAt) {
    snapshot = { state, lastSavedAt }
    listeners.forEach((l) => l())
  }
}

// ----- the local copy: the account's outbox (platform/work-offline) -----

/**
 * One outbox record per page + field (`setTitle:<id>` / `setBody:<id>`),
 * in the shape of the appendix's outbox format, so the writes lot reads
 * them next to its own ops.
 */
export interface EditOutboxRecord {
  seq: number
  opId: string
  at: string
  kind: 'setTitle' | 'setBody'
  target: string
  payload: { value: unknown }
  base: { title?: string; content?: string }
  state: 'pending'
}

const EDIT_KINDS = { title: 'setTitle', content: 'setBody' } as const

const OWN_ID = /^(setTitle|setBody):/

export const outboxIdOf = (blockId: string, field: SaveField): string =>
  `${EDIT_KINDS[field]}:${blockId}`

export function editToRecord(edit: PendingEdit): EditOutboxRecord {
  return {
    seq: edit.at,
    opId:
      typeof crypto !== 'undefined' && 'randomUUID' in crypto
        ? crypto.randomUUID()
        : `${edit.at}-${Math.random().toString(36).slice(2)}`,
    at: new Date(edit.at).toISOString(),
    kind: EDIT_KINDS[edit.field],
    target: edit.blockId,
    payload: { value: edit.value },
    base: { [edit.field]: edit.base },
    state: 'pending',
  }
}

function recordToEdit(r: EditOutboxRecord): PendingEdit | null {
  const field: SaveField | null = r.kind === 'setTitle' ? 'title' : r.kind === 'setBody' ? 'content' : null
  if (!field || typeof r.target !== 'string') return null
  return {
    blockId: r.target,
    field,
    value: r.payload?.value,
    base: r.base?.[field] ?? serializeField(field, undefined),
    at: Date.parse(r.at) || r.seq || Date.now(),
  }
}

/** Unconfirmed edits per account, in memory; the account's vault holds
 *  the durable copy (written through, in order). */
const storedByUser = new Map<string, Map<Key, PendingEdit>>()
const vaults = new Map<string, Vault>()

function readStored(): Record<Key, PendingEdit> {
  return userId ? Object.fromEntries(storedByUser.get(userId) ?? []) : {}
}

/** Load an account's unsent titles and bodies from its vault (once per
 *  sign-in, before `setSaveQueueUser`). */
export async function hydrateSaveQueue(user: string, vault: Vault): Promise<void> {
  const records = await vault.list<EditOutboxRecord>('outbox')
  const map = new Map<Key, PendingEdit>()
  for (const { id, value } of records) {
    // The outbox engine's own ops share the store under numeric ids.
    if (!OWN_ID.test(id)) continue
    const edit = recordToEdit(value)
    if (edit) map.set(keyOf(edit.blockId, edit.field), edit)
  }
  storedByUser.set(user, map)
  vaults.set(user, vault)
}

function logWriteError(err: unknown) {
  console.error('[offline] pending edit not stored', err)
}

/** Mirror every edit the server has not confirmed yet. Entries from an
 *  earlier session that are still waiting for replay are kept. */
function persist() {
  if (!userId) return
  const before = storedByUser.get(userId) ?? new Map<Key, PendingEdit>()
  const stored = new Map(before)
  for (const key of stored.keys()) {
    if (!pending.has(key) && !inflight.has(key) && !awaitingReplay.has(key) && !heldForReplay.has(key)) {
      stored.delete(key)
    }
  }
  for (const { edit } of inflight.values()) stored.set(keyOf(edit.blockId, edit.field), edit)
  for (const [key, edit] of pending) stored.set(key, edit)
  storedByUser.set(userId, stored)
  const vault = vaults.get(userId)
  if (vault) {
    for (const [key, edit] of stored) {
      if (before.get(key) !== edit) {
        void vault.put('outbox', outboxIdOf(edit.blockId, edit.field), editToRecord(edit)).catch(logWriteError)
      }
    }
    for (const [key, edit] of before) {
      if (!stored.has(key)) void vault.delete('outbox', outboxIdOf(edit.blockId, edit.field)).catch(logWriteError)
    }
  }
  emitPendingChanged()
}

/** Keys read from storage whose replay has not settled yet. */
const awaitingReplay = new Set<Key>()
/** Stored keys whose replay failed for now: their copy stays until a
 *  later replay settles them. */
const heldForReplay = new Set<Key>()

const keptKind = (field: SaveField): KeptKind => (field === 'title' ? 'title' : 'body')

/** Turn an edit the server refused for good into a kept version. */
function keepRefused(edit: PendingEdit, err: unknown, name?: string): boolean {
  return keepVersion({
    kind: keptKind(edit.field),
    target: edit.blockId,
    title: name ?? nameOf(edit.blockId),
    value: edit.value,
    code: refusalCode(err),
    params: refusalParams(err),
  })
}

function scheduleRetry() {
  if (retryTimer) return
  retryTimer = setTimeout(() => {
    retryTimer = null
    void flushAll()
    if (heldForReplay.size > 0) void replayStored()
  }, retryDelay)
  retryDelay = Math.min(retryDelay * 2, MAX_RETRY_DELAY)
}

/** Queue an edit; it is sent after `delay` ms of quiet, or on flush. */
export function queueSave(
  edit: { blockId: string; field: SaveField; value: unknown; base: string },
  opts: QueueOptions = {},
): void {
  const key = keyOf(edit.blockId, edit.field)
  const inflightEdit = inflight.get(key)?.edit
  // The base is what the server held before the first unsaved change.
  const base =
    pending.get(key)?.base ??
    (inflightEdit ? serializeField(edit.field, inflightEdit.value) : edit.base)
  pending.set(key, { ...edit, base, at: Date.now() })
  callbacks.set(key, opts)
  persist()
  const existing = timers.get(key)
  if (existing) clearTimeout(existing)
  timers.set(
    key,
    setTimeout(() => void flush(edit.blockId, edit.field), opts.delay ?? DEFAULT_DELAY),
  )
  notify()
}

/** Send the pending edit for this block + field now, if any. */
export async function flush(
  blockId: string,
  field: SaveField,
  opts: { keepalive?: boolean } = {},
): Promise<void> {
  const key = keyOf(blockId, field)
  const timer = timers.get(key)
  if (timer) {
    clearTimeout(timer)
    timers.delete(key)
  }
  // Keep writes to one block + field in order.
  const running = inflight.get(key)
  if (running) {
    if (opts.keepalive) return
    await running.done
    return flush(blockId, field, opts)
  }
  const edit = pending.get(key)
  if (!edit) return
  // Its page does not exist on the server yet: sent once it does.
  if (awaitsCreate(blockId)) return
  pending.delete(key)
  const done = send(key, edit, opts.keepalive ?? false)
  inflight.set(key, { edit, done })
  notify()
  await done
}

async function send(key: Key, edit: PendingEdit, keepalive: boolean): Promise<void> {
  const startedFor = generation
  try {
    let block: Block
    let overwritten: unknown[] = []
    if (edit.field === 'title') {
      const answer = await replayTitle(
        edit.blockId,
        typeof edit.value === 'string' ? edit.value : String(edit.value ?? ''),
        baseTitle(edit.base),
        keepalive ? { keepalive: true } : {},
      )
      block = answer.data
      overwritten = answer.superseded
        .filter((s) => s.cell === 'title' && serializeField('title', s.serverValue) !== serializeField('title', edit.value))
        .map((s) => s.serverValue)
    } else {
      // A body carries the one it was edited from: on a page others edit
      // live, the server merges in only this edit's changes instead of
      // putting back what it never saw them type.
      block = await updateBlock(
        edit.blockId,
        { content: edit.value },
        { ...(keepalive ? { keepalive: true } : {}), base: { content: JSON.parse(edit.base) as unknown } },
      )
    }
    if (startedFor !== generation) return
    // Last writer wins: the server title this edit replaced is kept.
    for (const serverValue of overwritten) {
      keepVersion({
        kind: 'title',
        target: edit.blockId,
        title: typeof edit.value === 'string' ? edit.value : nameOf(edit.blockId),
        value: serverValue,
        code: 'SUPERSEDED',
      })
    }
    inflight.delete(key)
    failing = [...pending.values()].length > 0 && failing
    rejected = false
    retryDelay = 2_000
    lastSavedAt = Date.now()
    persist()
    callbacks.get(key)?.onSaved?.(block, edit.value)
  } catch (err) {
    if (startedFor !== generation) return
    inflight.delete(key)
    if (classifyRefusal(err) === 'keep' && keepRefused(edit, err)) {
      rejected = true
      persist()
      callbacks.get(key)?.onRejected?.(err)
    } else {
      // Offline or server down: keep it (locally too) and try again.
      const newer = pending.get(key)
      pending.set(key, newer ? { ...newer, base: edit.base } : edit)
      failing = true
      persist()
      scheduleRetry()
    }
  } finally {
    notify()
  }
}

/** Send everything that is waiting. */
export async function flushAll(opts: { keepalive?: boolean } = {}): Promise<void> {
  const keys = new Set([...pending.keys(), ...timers.keys()])
  await Promise.all(
    [...keys].map((key) => {
      const [blockId, field] = key.split(':') as [string, SaveField]
      return flush(blockId, field, opts)
    }),
  )
}

export function hasUnsavedEdits(): boolean {
  return pending.size > 0 || inflight.size > 0
}

/** What waits for the server, one line per page + field, with the
 *  time of its latest edit. */
export function listUnsentEdits(): { blockId: string; field: SaveField; at: number }[] {
  const all = new Map<Key, PendingEdit>(Object.entries(readStored()))
  for (const { edit } of inflight.values()) all.set(keyOf(edit.blockId, edit.field), edit)
  for (const [key, edit] of pending) all.set(key, edit)
  return [...all.values()].map(({ blockId, field, at }) => ({ blockId, field, at }))
}

/** The server answers again: stop waiting for the next backoff step. */
export function retryNow(): void {
  if (retryTimer) clearTimeout(retryTimer)
  retryTimer = null
  retryDelay = 2_000
  void flushAll()
  void replayStored()
}

/** Edits of the signed-in account the server does not have yet: in
 *  memory, or kept on this device from an earlier session. */
export function hasUnsentEdits(): boolean {
  return hasUnsavedEdits() || Object.keys(readStored()).length > 0
}

/**
 * Re-send edits a previous session could not deliver. A title always
 * goes (last writer wins, the overwritten one is kept); a body only if
 * the server still holds the value it was made on, otherwise the user
 * decides.
 */
export async function replayStored(): Promise<void> {
  const stored = readStored()
  await Promise.all(
    Object.entries(stored).map(async ([key, edit]) => {
      if (pending.has(key) || inflight.has(key) || awaitingReplay.has(key)) return
      // The page is still to be created from this device's outbox.
      if (awaitsCreate(edit.blockId)) {
        heldForReplay.add(key)
        return
      }
      awaitingReplay.add(key)
      heldForReplay.delete(key)
      try {
        // The server's copy, never the offline one: comparing with a cached
        // body would decide a conflict on stale data.
        const block = await fetchPage(edit.blockId)
        const current = serializeField(edit.field, block.properties[edit.field])
        awaitingReplay.delete(key)
        if (current === serializeField(edit.field, edit.value)) {
          persist()
          return
        }
        // A title goes out on its own base: the server applies it and
        // hands back the one it overwrote (last writer wins).
        if (current === edit.base || edit.field === 'title') {
          queueSave(edit, { delay: 0 })
          return
        }
        const name = typeof block.properties.title === 'string' && block.properties.title
        // The server moved on: this device's version is kept, so that
        // closing the notice never loses it.
        const kept = addKept({
          kind: keptKind(edit.field),
          target: edit.blockId,
          title: name || '',
          value: edit.value,
          code: 'CONFLICT',
        })
        if (!kept) {
          heldForReplay.add(key)
          return
        }
        persist()
        toast.warning(
          i18n.t('errors:save.conflict', { name: name || i18n.t('common:untitled') }),
          {
            duration: Infinity,
            action: {
              label: i18n.t('errors:save.restoreMine'),
              onClick: () => {
                removeKept(kept.id)
                queueSave({ ...edit, base: current }, { delay: 0 })
              },
            },
          },
        )
      } catch (err) {
        awaitingReplay.delete(key)
        // Gone for good (deleted, no access): kept for the person to
        // recover. Otherwise it stays stored; the next `online` event
        // or the server's return retries.
        if (classifyRefusal(err) === 'keep' && keepRefused(edit, err)) persist()
        else {
          heldForReplay.add(key)
          scheduleRetry()
        }
      }
    }),
  )
}

/** Scope the local copy to the signed-in user and replay their leftovers.
 *
 *  access/account-menu — leaving an account forgets its queue in memory
 *  (its edits are already stored under its id, and replay at its next
 *  sign-in): a timer firing later would otherwise send them with the
 *  next account's token. */
export function setSaveQueueUser(id: string | null): void {
  if (id === userId) return
  if (userId !== null) forgetInMemory()
  userId = id
  if (!id) return
  // Edits typed while the account's vault was opening get their copy now.
  if (pending.size > 0 || inflight.size > 0) persist()
  void replayStored()
}

function forgetInMemory() {
  generation++
  timers.forEach(clearTimeout)
  timers.clear()
  pending.clear()
  inflight.clear()
  callbacks.clear()
  awaitingReplay.clear()
  heldForReplay.clear()
  if (retryTimer) clearTimeout(retryTimer)
  retryTimer = null
  retryDelay = 2_000
  failing = false
  rejected = false
  lastSavedAt = null
  notify()
  emitPendingChanged()
}

/** The person dealt with the refused edit (re-created or abandoned
 *  it): the page no longer says "not saved". */
export function acknowledgeRejected(): void {
  if (!rejected) return
  rejected = false
  notify()
}

export function subscribeSaveState(listener: () => void): () => void {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

export function getSaveSnapshot(): SaveSnapshot {
  return snapshot
}

/** Test-only: the unconfirmed edits kept for `user`, or null. */
export function storedEditsForTests(user: string): Record<string, PendingEdit> | null {
  const map = storedByUser.get(user)
  return map && map.size > 0 ? Object.fromEntries(map) : null
}

/** Test-only: edits an earlier session left for `user`. */
export function seedStoredEditsForTests(user: string, edits: Record<string, PendingEdit>): void {
  storedByUser.set(user, new Map(Object.entries(edits)))
}

/** Test-only: forget all state between tests. */
export function resetSaveQueueForTests(): void {
  forgetInMemory()
  userId = null
  storedByUser.clear()
  vaults.clear()
  snapshot = { state: 'idle', lastSavedAt: null }
}

// Reads answered from the vault show the titles still waiting here.
setPendingTitleSource((id) => {
  const key = keyOf(id, 'title')
  const edit = pending.get(key) ?? inflight.get(key)?.edit ?? (userId ? storedByUser.get(userId)?.get(key) : undefined)
  return edit && typeof edit.value === 'string' ? edit.value : undefined
})

// A page created on this device reached the server: what waited for it goes now.
onCreateSent((id) => {
  if ([...pending.values()].some((e) => e.blockId === id)) void flushAll()
  if (Object.values(readStored()).some((e) => e.blockId === id)) void replayStored()
})

if (typeof window !== 'undefined') {
  // Last chance while the tab closes: the local copy is already written,
  // the keepalive request usually lands before the page dies.
  window.addEventListener('pagehide', () => void flushAll({ keepalive: true }))
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'hidden') void flushAll({ keepalive: true })
  })
  window.addEventListener('beforeunload', (e) => {
    if (hasUnsavedEdits()) e.preventDefault()
  })
  window.addEventListener('online', () => {
    void flushAll()
    void replayStored()
  })
}
