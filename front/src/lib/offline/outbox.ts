/**
 * platform/work-offline, step 4 — the outbox: writes made on this
 * device, waiting for the server, sent in order.
 *
 * One ordered log per account, in the account vault's `outbox` store
 * (`seq` → op), so it survives a restart. Rules:
 * - Ops on one target go out strictly in `seq` order; different
 *   targets go out in parallel (bounded). An op waits for the create of
 *   the block it targets or nests under, when that create is still in
 *   the log: creates choose their block id here, so later ops can point
 *   at a block the server does not have yet.
 * - The server is idempotent on creates (client id) and the rest are
 *   last-writer-wins merges, so a resend after a lost answer is safe:
 *   on start, `inflight` ops simply go back to `pending`.
 * - A refusal worth retrying (no answer, 401/408/429/5xx) waits with a
 *   backoff, cut short when the server answers again. Any other refusal
 *   turns the op (and the ops that depend on a refused create) into
 *   kept versions. An op leaves the log only once its kept versions
 *   were written: until then it stays here in state `kept`.
 * - A write that overwrote a server value it was not made on answers
 *   `superseded`: the overwritten value becomes a kept version too.
 * - Protected cells enter the log sealed (an envelope) or not at all.
 */
import {
  createEntry,
  createPage,
  deleteBlock,
  replayEntryValues,
  replayTitle,
  type EntryValues,
  type SupersededValue,
} from '../api'
import { isEnvelope } from '../crypto/values'
import { onServerBack } from './connectivity'
import { addKept, keepVersion, nameOf, type NewKeptVersion } from './kept'
import { classifyRefusal, refusalCode, refusalParams } from './refusal'
import { setQueuedOpsSource } from './overlay'
import { emitPendingChanged } from './signal'
import type { Vault } from './store'

export { isEnvelope }

export type OutboxKind = 'createEntry' | 'setCells' | 'setTitle' | 'trash' | 'createPage'
export type OutboxState = 'pending' | 'inflight' | 'kept'

export interface OutboxOp {
  seq: number
  /** uuid v7, one per queued op. */
  opId: string
  /** ISO time the op was queued. */
  at: string
  kind: OutboxKind
  /** The block the op acts on; chosen here for creates. */
  target: string
  /** Collection of a new entry, parent page of a new page. */
  parent?: string
  /** createEntry `{title?, values?}` · setCells `{values}` ·
   *  setTitle `{title}` · createPage / trash `{}`. */
  payload: { title?: string; values?: EntryValues }
  /** Per cell (or `title`), the server value the edit was made on. */
  base?: Record<string, unknown>
  state: OutboxState
  /** Name of the page or entry when queued, for kept versions. */
  label?: string
  /** State `kept`: the kept versions still to be written. */
  keep?: NewKeptVersion[]
}

interface Common {
  /** Name of the page or entry, shown if the op is ever kept. */
  label?: string
}

export type NewOutboxOp =
  | (Common & {
      kind: 'createEntry'
      parent: string
      target?: string
      title?: string
      values?: EntryValues
      /** Columns of the collection that are protected. */
      protectedColumns?: string[]
    })
  | (Common & { kind: 'createPage'; parent?: string; target?: string })
  | (Common & {
      kind: 'setCells'
      target: string
      values: EntryValues
      /** Per cell, the value it was edited on (`null`: it was empty). */
      base?: Record<string, unknown>
      protectedColumns?: string[]
    })
  | (Common & { kind: 'setTitle'; target: string; title: string; base?: string })
  | (Common & { kind: 'trash'; target: string })

/** A clear value offered for a protected column: never queued. */
export class ProtectedValueError extends Error {
  readonly code = 'PROTECTED_CLEAR_VALUE'
  readonly column: string
  constructor(column: string) {
    super(`Protected column "${column}" must be sealed before it is queued`)
    this.name = 'ProtectedValueError'
    this.column = column
  }
}

export class OutboxNotStartedError extends Error {
  readonly code = 'OUTBOX_NOT_STARTED'
  constructor() {
    super('The outbox has no vault yet')
    this.name = 'OutboxNotStartedError'
  }
}

// ----- uuid v7 -----

const hex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('')

/** A time-ordered uuid (RFC 9562 version 7). */
export function uuidv7(now: number = Date.now()): string {
  const b = new Uint8Array(16)
  crypto.getRandomValues(b)
  let t = now
  for (let i = 5; i >= 0; i--) {
    b[i] = t % 256
    t = Math.floor(t / 256)
  }
  b[6] = (b[6] & 0x0f) | 0x70
  b[8] = (b[8] & 0x3f) | 0x80
  const h = hex(b)
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`
}

// ----- engine state -----

const MAX_PARALLEL = 4
const BACKOFF_MIN_MS = 1_000
const BACKOFF_MAX_MS = 60_000

let vault: Vault | null = null
/** Bumped on start/stop: an answer from an older run touches nothing. */
let generation = 0
let nextSeq = 1
const ops = new Map<number, OutboxOp>()
const running = new Set<number>()
const retryAt = new Map<number, number>()
const attempts = new Map<number, number>()
let retryTimer: ReturnType<typeof setTimeout> | null = null
let offServerBack: (() => void) | null = null
let idleWaiters: Array<() => void> = []
const listeners = new Set<() => void>()
let snapshot: OutboxOp[] | null = null
const createSentListeners = new Set<(id: string) => void>()
const sentListeners = new Set<(ops: OutboxOp[]) => void>()
/** Ops the server accepted since the log last went idle. */
let sentBatch: OutboxOp[] = []

/** Vault writes go one after the other: a send finishing and an
 *  enqueue coalescing never interleave their put and delete. */
let chain: Promise<unknown> = Promise.resolve()
function serial<T>(fn: () => Promise<T>): Promise<T> {
  const run = chain.then(fn)
  chain = run.catch(() => undefined)
  return run
}

const keyOf = (seq: number) => String(seq)
/** The outbox store is shared with the save queue (`setTitle:<id>` /
 *  `setBody:<id>` records): only numeric ids are ops of this log. */
const isOwnId = (id: string) => /^\d+$/.test(id)
const isCreate = (op: OutboxOp) => op.kind === 'createEntry' || op.kind === 'createPage'

function emit() {
  snapshot = null
  listeners.forEach((l) => l())
  emitPendingChanged()
}

async function save(v: Vault, op: OutboxOp): Promise<void> {
  await v.put('outbox', keyOf(op.seq), op)
}

async function drop(v: Vault, op: OutboxOp): Promise<void> {
  await v.delete('outbox', keyOf(op.seq))
}

// ----- enqueue -----

function checkSealed(values: EntryValues | undefined, protectedColumns: string[] | undefined) {
  if (!values || !protectedColumns) return
  for (const column of protectedColumns) {
    if (!(column in values)) continue
    const value = values[column]
    // Clearing a protected cell writes no clear text.
    if (value === null) continue
    if (!isEnvelope(value)) throw new ProtectedValueError(column)
  }
}

function lastOpOn(target: string): OutboxOp | undefined {
  let last: OutboxOp | undefined
  for (const op of ops.values()) {
    if (op.target !== target || op.state === 'kept') continue
    if (!last || op.seq > last.seq) last = op
  }
  return last
}

function coalesce(last: OutboxOp, input: NewOutboxOp): OutboxOp | null {
  if (last.state !== 'pending' || running.has(last.seq) || last.kind !== input.kind) return null
  if (input.kind === 'setCells') {
    const base = { ...(last.base ?? {}) }
    for (const [cell, value] of Object.entries(input.base ?? {})) {
      if (!(cell in base)) base[cell] = value
    }
    return {
      ...last,
      payload: { values: { ...(last.payload.values ?? {}), ...input.values } },
      ...(Object.keys(base).length > 0 ? { base } : {}),
      label: input.label ?? last.label,
    }
  }
  if (input.kind === 'setTitle') {
    const base =
      last.base && 'title' in last.base
        ? last.base
        : input.base !== undefined
          ? { title: input.base }
          : undefined
    return {
      ...last,
      payload: { title: input.title },
      ...(base ? { base } : {}),
      label: input.label ?? last.label,
    }
  }
  return null
}

function fresh(input: NewOutboxOp, seq: number): OutboxOp {
  const common = {
    seq,
    opId: uuidv7(),
    at: new Date().toISOString(),
    state: 'pending' as const,
    ...(input.label !== undefined ? { label: input.label } : {}),
  }
  switch (input.kind) {
    case 'createEntry': {
      const payload: OutboxOp['payload'] = {}
      if (input.title !== undefined) payload.title = input.title
      if (input.values && Object.keys(input.values).length > 0) payload.values = input.values
      return { ...common, kind: 'createEntry', target: input.target ?? uuidv7(), parent: input.parent, payload }
    }
    case 'createPage':
      return {
        ...common,
        kind: 'createPage',
        target: input.target ?? uuidv7(),
        ...(input.parent ? { parent: input.parent } : {}),
        payload: {},
      }
    case 'setCells':
      return {
        ...common,
        kind: 'setCells',
        target: input.target,
        payload: { values: input.values },
        ...(input.base && Object.keys(input.base).length > 0 ? { base: input.base } : {}),
      }
    case 'setTitle':
      return {
        ...common,
        kind: 'setTitle',
        target: input.target,
        payload: { title: input.title },
        ...(input.base !== undefined ? { base: { title: input.base } } : {}),
      }
    case 'trash':
      return { ...common, kind: 'trash', target: input.target, payload: {} }
  }
}

/**
 * Queue a write. Resolves with the op as stored (for a create, its
 * `target` is the new block's id), once it is in the vault. Throws
 * `ProtectedValueError` for a clear value in a protected column, and
 * `OutboxNotStartedError` before `startOutbox`.
 */
export function enqueue(input: NewOutboxOp): Promise<OutboxOp> {
  if (input.kind === 'setCells' || input.kind === 'createEntry') {
    checkSealed(input.values, input.protectedColumns)
  }
  const v = vault
  if (!v) return Promise.reject(new OutboxNotStartedError())
  const gen = generation
  return serial(async () => {
    if (gen !== generation) throw new OutboxNotStartedError()
    const last = input.target ? lastOpOn(input.target) : undefined
    const merged = last ? coalesce(last, input) : null
    const op = merged ?? fresh(input, nextSeq)
    await save(v, op)
    if (gen !== generation) throw new OutboxNotStartedError()
    if (!merged) nextSeq = op.seq + 1
    ops.set(op.seq, op)
    emit()
    return op
  }).then((op) => {
    pump()
    return op
  })
}

// ----- sending -----

function mentions(op: OutboxOp, id: string): boolean {
  for (const value of Object.values(op.payload.values ?? {})) {
    if (value === id) return true
    if (Array.isArray(value) && value.includes(id)) return true
  }
  return false
}

function blocked(op: OutboxOp): boolean {
  for (const o of ops.values()) {
    if (o.seq === op.seq || o.state === 'kept') continue
    if (o.seq < op.seq && o.target === op.target) return true
    // Any seq: coalescing can fold a later reference to a new block
    // into an op queued before that block's create.
    if (isCreate(o) && o.target !== op.target && (o.target === op.parent || mentions(op, o.target))) {
      return true
    }
  }
  return false
}

function ready(op: OutboxOp, now: number): boolean {
  return (
    op.state === 'pending' &&
    !running.has(op.seq) &&
    (retryAt.get(op.seq) ?? 0) <= now &&
    !blocked(op)
  )
}

function pump() {
  if (!vault) return settleIdle()
  const now = Date.now()
  const candidates = [...ops.values()].sort((a, b) => a.seq - b.seq)
  for (const op of candidates) {
    if (running.size >= MAX_PARALLEL) break
    if (ready(op, now)) void send(op)
  }
  settleIdle()
}

function settleIdle() {
  if (running.size > 0) return
  const now = Date.now()
  if (vault && [...ops.values()].some((op) => ready(op, now))) return
  if (sentBatch.length > 0) {
    const batch = sentBatch
    sentBatch = []
    sentListeners.forEach((l) => l(batch))
  }
  const waiters = idleWaiters
  idleWaiters = []
  waiters.forEach((w) => w())
}

function scheduleRetry() {
  if (retryTimer) clearTimeout(retryTimer)
  retryTimer = null
  if (retryAt.size === 0) return
  const next = Math.min(...retryAt.values())
  retryTimer = setTimeout(() => {
    retryTimer = null
    pump()
  }, Math.max(0, next - Date.now()))
}

async function dispatch(op: OutboxOp): Promise<SupersededValue[]> {
  switch (op.kind) {
    case 'createEntry':
      await createEntry(op.parent ?? '', { id: op.target, ...op.payload })
      return []
    case 'createPage':
      await createPage({ id: op.target, ...(op.parent ? { parentId: op.parent } : {}) })
      return []
    case 'setCells':
      return (await replayEntryValues(op.target, op.payload.values ?? {}, op.base)).superseded
    case 'setTitle': {
      const base = op.base?.title
      return (await replayTitle(op.target, op.payload.title ?? '', typeof base === 'string' ? base : undefined))
        .superseded
    }
    case 'trash':
      await deleteBlock(op.target)
      return []
  }
}

async function send(op: OutboxOp): Promise<void> {
  const v = vault
  const gen = generation
  if (!v) return
  running.add(op.seq)
  try {
    const inflight: OutboxOp = { ...op, state: 'inflight' }
    await serial(() => save(v, inflight))
    if (gen !== generation) return
    ops.set(op.seq, inflight)
    emit()

    let superseded: SupersededValue[] = []
    let failure: unknown = null
    let failed = false
    try {
      superseded = await dispatch(inflight)
    } catch (err) {
      failed = true
      failure = err
    }
    if (gen !== generation) return

    if (!failed) {
      retryAt.delete(op.seq)
      attempts.delete(op.seq)
      const keep = superseded.map((s) => supersededRecord(inflight, s))
      await serial(() => (keep.length > 0 ? keepOps([{ ...inflight, state: 'kept', keep }]) : forget(v, inflight)))
      if (gen !== generation) return
      sentBatch.push(inflight)
      if (isCreate(inflight)) createSentListeners.forEach((l) => l(inflight.target))
      return
    }
    // A trash the server no longer finds is done: the block is gone
    // (or out of reach) either way, often by this very op's lost answer.
    if (inflight.kind === 'trash' && (failure as { status?: number } | null)?.status === 404) {
      await serial(() => forget(v, inflight))
      return
    }
    if (classifyRefusal(failure) === 'keep') {
      const code = refusalCode(failure)
      const params = refusalParams(failure)
      await serial(() => keepOps(withDependents(inflight).map((o) => ({ ...o, state: 'kept', keep: records(o, code, params) }))))
      return
    }
    const n = (attempts.get(op.seq) ?? 0) + 1
    attempts.set(op.seq, n)
    retryAt.set(op.seq, Date.now() + Math.min(BACKOFF_MIN_MS * 2 ** (n - 1), BACKOFF_MAX_MS))
    const back: OutboxOp = { ...inflight, state: 'pending' }
    await serial(() => save(v, back))
    if (gen !== generation) return
    ops.set(op.seq, back)
    emit()
    scheduleRetry()
  } catch {
    // The vault refused a write: the op stays as the vault last held
    // it, and is tried again at the next flush or start.
    const current = ops.get(op.seq)
    if (current && current.state === 'inflight') ops.set(op.seq, { ...current, state: 'pending' })
  } finally {
    running.delete(op.seq)
    if (gen === generation) pump()
  }
}

async function forget(v: Vault, op: OutboxOp): Promise<void> {
  await drop(v, op)
  ops.delete(op.seq)
  emit()
}

/** The op and, for a create, every later op that cannot happen
 *  without it: ops on the new block, and blocks created under it. */
function withDependents(op: OutboxOp): OutboxOp[] {
  const out = [op]
  if (!isCreate(op)) return out
  const gone = new Set([op.target])
  for (const o of [...ops.values()].sort((a, b) => a.seq - b.seq)) {
    if (o.seq <= op.seq || o.state === 'kept') continue
    if (gone.has(o.target) || (o.parent !== undefined && gone.has(o.parent))) {
      out.push(o)
      if (isCreate(o)) gone.add(o.target)
    }
  }
  return out
}

function labelOf(op: OutboxOp): string {
  return op.label ?? nameOf(op.target)
}

function records(op: OutboxOp, code: string, params?: Record<string, unknown>): NewKeptVersion[] {
  const common = {
    opId: op.opId,
    target: op.target,
    title: labelOf(op),
    code,
    ...(params ? { params } : {}),
  }
  const cells = Object.entries(op.payload.values ?? {}).map(([cell, value]) => ({
    ...common,
    kind: 'cell' as const,
    cell,
    value,
  }))
  switch (op.kind) {
    case 'setCells':
      return cells
    case 'setTitle':
      return [{ ...common, kind: 'title', value: op.payload.title ?? '' }]
    case 'createEntry': {
      // One entry to re-create: its versions say where, and share the opId.
      const from = { origin: 'createEntry' as const, ...(op.parent ? { parent: op.parent } : {}) }
      return [
        { ...common, ...from, kind: 'title', value: op.payload.title ?? '' },
        ...cells.map((c) => ({ ...c, ...from })),
      ]
    }
    case 'createPage':
    case 'trash':
      return [{ ...common, kind: 'title', value: labelOf(op) }]
  }
}

function supersededRecord(op: OutboxOp, s: SupersededValue): NewKeptVersion {
  const common = { opId: op.opId, target: op.target, title: labelOf(op), code: 'SUPERSEDED' }
  if (op.kind === 'setTitle' && s.cell === 'title') {
    return { ...common, kind: 'title', value: s.serverValue }
  }
  return { ...common, kind: 'cell', cell: s.cell, value: s.serverValue }
}

/**
 * Turn ops into kept versions. Each op is first stored in state `kept`
 * with the versions it still owes; it leaves the log only once all of
 * them were written. One notice for the whole batch.
 */
async function keepOps(batch: OutboxOp[]): Promise<void> {
  const v = vault
  if (!v) return
  for (const op of batch) {
    await save(v, op)
    ops.set(op.seq, op)
    retryAt.delete(op.seq)
  }
  emit()
  let noticed = false
  for (const op of batch) await materialize(v, op, () => {
    if (noticed) return false
    noticed = true
    return true
  })
}

async function materialize(v: Vault, op: OutboxOp, notify: () => boolean): Promise<void> {
  const left: NewKeptVersion[] = []
  for (const record of op.keep ?? []) {
    const kept = notify() ? keepVersion(record) : addKept(record) !== null
    if (!kept) left.push(record)
  }
  if (left.length === 0) {
    await forget(v, op)
    return
  }
  const rest: OutboxOp = { ...op, keep: left }
  await save(v, rest)
  ops.set(op.seq, rest)
}

// ----- public surface -----

/** Send what can go now. Resolves once nothing is in flight and
 *  nothing else is ready (the rest waits for a backoff or a create). */
export function flush(): Promise<void> {
  if (!vault) return Promise.resolve()
  return new Promise<void>((resolve) => {
    idleWaiters.push(resolve)
    pump()
  })
}

/** Ops that still wait for the server, in `seq` order. The same array
 *  is returned until something changes. */
export function pendingOps(): OutboxOp[] {
  snapshot ??= [...ops.values()].filter((op) => op.state !== 'kept').sort((a, b) => a.seq - b.seq)
  return snapshot
}

/** True while this device's log still holds the create of `id`: the
 *  server does not know that block yet. */
export function awaitsCreate(id: string): boolean {
  for (const op of ops.values()) {
    if (op.state !== 'kept' && isCreate(op) && op.target === id) return true
  }
  return false
}

/** True when a write on `id` must go through the log: something on it
 *  (or its create) still waits there, so a direct call would overtake it. */
export function hasPendingOn(id: string): boolean {
  for (const op of ops.values()) {
    if (op.state !== 'kept' && op.target === id) return true
  }
  return false
}

/** Called with the id of each block this log created on the server. */
export function onCreateSent(listener: (id: string) => void): () => void {
  createSentListeners.add(listener)
  return () => createSentListeners.delete(listener)
}

/** Called once the log goes idle, with every op the server accepted
 *  meanwhile (screens refetch what the server computed from them). */
export function onOpsSent(listener: (ops: OutboxOp[]) => void): () => void {
  sentListeners.add(listener)
  return () => sentListeners.delete(listener)
}

setQueuedOpsSource(pendingOps)

export function subscribeOutbox(listener: () => void): () => void {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

/**
 * Load the account's log and start sending. Ops caught in flight by a
 * restart go back to `pending` (the server is idempotent); kept
 * versions a previous run could not write are written now.
 */
export async function startOutbox(v: Vault): Promise<void> {
  stopOutbox()
  const gen = generation
  vault = v
  const stored = await v.list<OutboxOp>('outbox')
  if (gen !== generation) return
  const loaded = stored
    .filter((s) => isOwnId(s.id))
    .map((s) => s.value)
    .sort((a, b) => a.seq - b.seq)
  for (const op of loaded) {
    const current = op.state === 'inflight' ? { ...op, state: 'pending' as const } : op
    if (current !== op) await serial(() => save(v, current))
    if (gen !== generation) return
    ops.set(current.seq, current)
    nextSeq = Math.max(nextSeq, current.seq + 1)
  }
  offServerBack = onServerBack(() => {
    retryAt.clear()
    scheduleRetry()
    pump()
  })
  emit()
  for (const op of loaded) {
    const current = ops.get(op.seq)
    if (current?.state === 'kept') {
      await serial(() => materialize(v, current, () => false))
      if (gen !== generation) return
    }
  }
  emit()
  pump()
}

/** Stop sending and forget the in-memory copy (the vault keeps it). */
export function stopOutbox(): void {
  generation++
  vault = null
  if (retryTimer) clearTimeout(retryTimer)
  retryTimer = null
  offServerBack?.()
  offServerBack = null
  ops.clear()
  running.clear()
  retryAt.clear()
  attempts.clear()
  sentBatch = []
  nextSeq = 1
  const waiters = idleWaiters
  idleWaiters = []
  waiters.forEach((w) => w())
  emit()
}
