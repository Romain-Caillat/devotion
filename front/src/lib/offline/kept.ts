/**
 * platform/work-offline, step 1 — kept versions ("À récupérer").
 *
 * A change the server refused for good (page or entry gone or no
 * longer accessible, column removed, read-only device) is never
 * dropped: it lands here, per account, until the person copies it,
 * re-creates it or abandons it. After 30 days it expires (owner
 * decision "durée de vie") and is dropped when the list is read.
 *
 * Storage is hidden behind `listKept` / `addKept` / `removeKept` /
 * `subscribeKept`: an in-memory list per account, written through to
 * the account's encrypted vault (`store.ts`, store `kept`).
 *
 * Invariant: a caller deletes its own copy of a change only once
 * `addKept` returned a record; if the kept version could not be
 * written, the original copy stays where it was.
 */
import { toast } from 'sonner'
import { i18n } from '@/i18n'
import { isProtected } from '../crypto/values'
import { classifyRefusal, refusalCode, refusalParams } from './refusal'
import type { Vault } from './store'

export type KeptKind = 'title' | 'body' | 'cell'

export interface KeptVersion {
  id: string
  /** The queued operation it came from, when there was one. */
  opId?: string
  kind: KeptKind
  /** The page or entry the change was made on. */
  target: string
  /** Name of that page or entry when the change was made ("" if unknown). */
  title: string
  /** Column name, for a cell. */
  cell?: string
  /** What the person typed: a string (title), a body value, a cell value. */
  value: unknown
  /** Server code of the refusal (`NOT_FOUND`, `VALIDATION_ERROR_*`, …). */
  code: string
  params?: Record<string, unknown>
  /** Set when it comes from an entry created on this device that the
   *  server refused: its versions (title, one per cell) share an `opId`
   *  and can re-create the entry in `parent`, its database. */
  origin?: 'createEntry'
  parent?: string
  /** Milliseconds since epoch. */
  at: number
}

export type NewKeptVersion = Omit<KeptVersion, 'id' | 'at'> & { at?: number }

export const KEPT_LIFETIME_MS = 30 * 24 * 60 * 60 * 1000

let keptUser: string | null = null
let cache: KeptVersion[] | null = null
const listeners = new Set<() => void>()
/** Kept versions per account, in memory; the account's vault holds
 *  the durable copy (written through, in order). */
const mirrors = new Map<string, KeptVersion[]>()
const vaults = new Map<string, Vault>()

function emit() {
  listeners.forEach((l) => l())
}

function read(): KeptVersion[] {
  return keptUser ? [...(mirrors.get(keptUser) ?? [])] : []
}

function write(list: KeptVersion[]): boolean {
  if (!keptUser) return false
  const before = new Map((mirrors.get(keptUser) ?? []).map((v) => [v.id, v]))
  mirrors.set(keptUser, list)
  const vault = vaults.get(keptUser)
  if (vault) {
    const after = new Set(list.map((v) => v.id))
    for (const v of list) {
      if (before.get(v.id) !== v) void vault.put('kept', v.id, v).catch(logWriteError)
    }
    for (const id of before.keys()) {
      if (!after.has(id)) void vault.delete('kept', id).catch(logWriteError)
    }
  }
  return true
}

function logWriteError(err: unknown) {
  console.error('[offline] kept version not stored', err)
}

/** Load an account's kept versions from its vault (once per sign-in,
 *  before `setKeptUser`); later changes are written through to it, in
 *  order, so a kept version always lands before the queue deletes its
 *  own copy. */
export async function hydrateKept(userId: string, vault: Vault): Promise<void> {
  const stored = await vault.list<KeptVersion>('kept')
  mirrors.set(
    userId,
    stored.map((r) => r.value),
  )
  vaults.set(userId, vault)
  if (userId === keptUser) {
    cache = null
    emit()
  }
}

/** Kept versions of the signed-in account, newest first. Expired ones
 *  are dropped here. The same array is returned until something changes. */
export function listKept(now: number = Date.now()): KeptVersion[] {
  if (cache) {
    if (!cache.some((v) => now - v.at > KEPT_LIFETIME_MS)) return cache
  }
  const all = read()
  const alive = all.filter((v) => now - v.at <= KEPT_LIFETIME_MS)
  if (alive.length !== all.length) write(alive)
  cache = alive.sort((a, b) => b.at - a.at)
  return cache
}

const sameSpot = (a: Pick<KeptVersion, 'kind' | 'target' | 'cell'>, b: typeof a) =>
  a.kind === b.kind && a.target === b.target && (a.cell ?? '') === (b.cell ?? '')

function newId(): string {
  return typeof crypto !== 'undefined' && 'randomUUID' in crypto
    ? crypto.randomUUID()
    : `${Date.now()}-${Math.random().toString(36).slice(2)}`
}

/**
 * Keep a refused change. A later refusal for the same spot (same page
 * field, same cell) replaces the earlier one: it holds everything the
 * earlier one held, plus what was typed since. Returns the record, or
 * null when nothing could be written (no account, storage full).
 */
export function addKept(input: NewKeptVersion): KeptVersion | null {
  if (!keptUser) return null
  const record: KeptVersion = { ...input, id: newId(), at: input.at ?? Date.now() }
  const rest = read().filter((v) => !sameSpot(v, record))
  if (!write([record, ...rest])) return null
  cache = null
  emit()
  return record
}

export function removeKept(id: string): void {
  const list = read()
  const next = list.filter((v) => v.id !== id)
  if (next.length === list.length) return
  write(next)
  cache = null
  emit()
}

export function subscribeKept(listener: () => void): () => void {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

/** Scope kept versions to the signed-in account. */
export function setKeptUser(id: string | null): void {
  if (id === keptUser) return
  keptUser = id
  cache = null
  emit()
}

/** Keep a refused change and tell the person. True once kept. */
export function keepVersion(input: NewKeptVersion): boolean {
  // One notice per spot: typing on a page trashed elsewhere refuses
  // every debounced save, and each only refreshes the kept version.
  const known = read().some((v) => sameSpot(v, input))
  const record = addKept(input)
  if (!record) return false
  if (known) return true
  const name = record.title || i18n.t('common:untitled')
  toast.warning(i18n.t('sidebar:offline.kept.toast', { name }), {
    description: i18n.t('sidebar:offline.kept.toastHint'),
    duration: 10_000,
    action: { label: i18n.t('sidebar:offline.kept.show'), onClick: requestKeptList },
  })
  return true
}

/**
 * A cell edit failed: when the server refused it for good (entry gone
 * or no longer accessible, column removed, read-only device), keep the
 * value and tell the person. True when kept (the caller then shows no
 * error of its own); false for a failure worth retrying, or when it
 * could not be kept, and the caller reports it as before.
 */
export function keepRefusedCell(
  err: unknown,
  cell: { entryId: string; entryTitle: string; column: string; value: unknown },
): boolean {
  if (classifyRefusal(err) !== 'keep') return false
  return keepVersion({
    kind: 'cell',
    target: cell.entryId,
    title: cell.entryTitle,
    cell: cell.column,
    value: cell.value,
    code: refusalCode(err),
    params: refusalParams(err),
  })
}

// ----- names of the pages changes were made on -----

export type BlockResolver = (id: string) => { name: string; path: string } | undefined

let blockResolver: BlockResolver | null = null

/** The shell registers how to name a page, and where it opens, from
 *  what it already holds (the page tree): a refused page is usually
 *  gone from the server. */
export function setBlockResolver(resolver: BlockResolver | null): void {
  blockResolver = resolver
}

export function nameOf(id: string): string {
  return blockResolver?.(id)?.name ?? ''
}

export function pathOf(id: string): string {
  return blockResolver?.(id)?.path ?? `/page/${id}`
}

// ----- "show me" from the toast -----

const openListeners = new Set<() => void>()

export function requestKeptList(): void {
  openListeners.forEach((l) => l())
}

export function onKeptListRequested(listener: () => void): () => void {
  openListeners.add(listener)
  return () => openListeners.delete(listener)
}

// ----- readable text of a kept value -----

function nodeText(node: unknown): string {
  if (!node || typeof node !== 'object') return ''
  const n = node as { text?: unknown; children?: unknown }
  if (typeof n.text === 'string') return n.text
  return Array.isArray(n.children) ? n.children.map(nodeText).join('') : ''
}

/** The text a person would paste elsewhere, or null for a protected
 *  value (its clear text is never kept on this device). */
export function keptText(version: Pick<KeptVersion, 'kind' | 'value'>): string | null {
  const { value } = version
  if (isProtected(value)) return null
  if (version.kind === 'body') {
    return Array.isArray(value) ? value.map(nodeText).join('\n') : ''
  }
  if (value === null || value === undefined) return ''
  if (Array.isArray(value)) return value.map((v) => String(v)).join(', ')
  if (typeof value === 'object') return JSON.stringify(value)
  return String(value)
}

/** Test-only. */
export function resetKeptForTests(): void {
  keptUser = null
  cache = null
  mirrors.clear()
  vaults.clear()
  blockResolver = null
  listeners.clear()
  openListeners.clear()
}
