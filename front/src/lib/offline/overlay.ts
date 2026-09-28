/**
 * platform/work-offline, step 4 — what this device changed and the
 * server does not have yet, laid over what the vault answers.
 *
 * The vault keeps server answers as they came; the outbox keeps the
 * writes made since. A read answered from the vault is shown with the
 * writes on top: an entry created offline is in its database's list,
 * a cell changed offline shows its new value, a page trashed offline
 * is gone, a page created offline is in the tree. So an offline
 * reload shows the same screen as before it.
 *
 * Pure: the ops come in as an argument. Titles typed on a page go
 * through the save queue, which registers where to read them.
 */
import type { Block } from '../types'
import type { OutboxOp } from './outbox'

let titleSource: (id: string) => string | undefined = () => undefined
let opsSource: () => readonly OutboxOp[] = () => []

/** The outbox says which ops wait (kept apart: the API layer reads
 *  them without importing the engine that imports it). */
export function setQueuedOpsSource(fn: () => readonly OutboxOp[]): void {
  opsSource = fn
}

/** The ops still waiting in this device's outbox. */
export function queuedOps(): readonly OutboxOp[] {
  return opsSource()
}

/** The save queue says which page titles wait for the server. */
export function setPendingTitleSource(fn: (id: string) => string | undefined): void {
  titleSource = fn
}

function pendingTitle(id: string): string | undefined {
  try {
    return titleSource(id)
  } catch {
    return undefined
  }
}

/** The block a queued create will make, as screens show it meanwhile. */
export function blockOfOp(op: OutboxOp): Block {
  const properties: Record<string, unknown> = {}
  const title = pendingTitle(op.target) ?? op.payload.title
  if (title !== undefined) properties.title = title
  if (op.kind === 'createEntry' && op.payload.values) properties.values = { ...op.payload.values }
  return {
    id: op.target,
    type: 'page',
    parentId: op.parent ?? null,
    // After what the server already holds, in the order they were made.
    sortOrder: Date.parse(op.at) || op.seq,
    version: 0,
    properties,
    encryptionTier: 0,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: op.at,
    updatedAt: op.at,
  }
}

interface Changes {
  trashed: Set<string>
  cells: Map<string, Record<string, unknown>>
  titles: Map<string, string>
  created: OutboxOp[]
}

function changesOf(ops: readonly OutboxOp[]): Changes {
  const c: Changes = { trashed: new Set(), cells: new Map(), titles: new Map(), created: [] }
  for (const op of [...ops].sort((a, b) => a.seq - b.seq)) {
    if (op.state === 'kept') continue
    if (op.kind === 'trash') c.trashed.add(op.target)
    else if (op.kind === 'setTitle' && op.payload.title !== undefined) c.titles.set(op.target, op.payload.title)
    else if (op.kind === 'setCells' && op.payload.values) {
      c.cells.set(op.target, { ...(c.cells.get(op.target) ?? {}), ...op.payload.values })
    } else if (op.kind === 'createEntry' || op.kind === 'createPage') c.created.push(op)
  }
  return c
}

function isBlock(v: unknown): v is Block {
  if (!v || typeof v !== 'object') return false
  const o = v as Partial<Block>
  return typeof o.id === 'string' && typeof o.type === 'string' && !!o.properties && typeof o.properties === 'object'
}

function applyToBlock(block: Block, c: Changes): Block {
  const cells = c.cells.get(block.id)
  const title = pendingTitle(block.id) ?? c.titles.get(block.id)
  if (!cells && title === undefined) return block
  const properties = { ...block.properties }
  if (title !== undefined) properties.title = title
  if (cells) {
    const values = { ...((properties.values as Record<string, unknown> | undefined) ?? {}) }
    for (const [cell, value] of Object.entries(cells)) {
      if (value === null) delete values[cell]
      else values[cell] = value
    }
    properties.values = values
  }
  return { ...block, properties }
}

export interface OverlayContext {
  /** The answer lists the entries of this database (`collectionEntries`). */
  collectionId?: string
  /** The answer is the page tree (a top-level array of blocks). */
  tree?: boolean
}

/** A copy of `data` with the queued writes of `ops` (and titles typed
 *  offline) laid over it. */
export function overlayPending<T>(data: T, ops: readonly OutboxOp[], ctx: OverlayContext = {}): T {
  const c = changesOf(ops)
  const walk = (value: unknown, key: string | null): unknown => {
    if (Array.isArray(value)) {
      const out = value.filter((v) => !(isBlock(v) && c.trashed.has(v.id))).map((v) => walk(v, null))
      const appendTo =
        key === null && ctx.tree && value === (data as unknown)
          ? () => true
          : key === 'collectionEntries' && ctx.collectionId
            ? (op: OutboxOp) => op.kind === 'createEntry' && op.parent === ctx.collectionId
            : null
      if (appendTo) {
        const present = new Set(out.filter(isBlock).map((b) => b.id))
        for (const op of c.created) {
          if (!present.has(op.target) && !c.trashed.has(op.target) && appendTo(op)) {
            out.push(applyToBlock(blockOfOp(op), c))
          }
        }
      }
      return out
    }
    if (isBlock(value)) return applyToBlock(value, c)
    if (value && typeof value === 'object') {
      return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, walk(v, k)]))
    }
    return value
  }
  return walk(data, null) as T
}

/** The block a queued create of `id` will make, with later writes on
 *  it, or undefined when `id` is not created by this device's log. */
export function pendingBlock(id: string, ops: readonly OutboxOp[]): Block | undefined {
  const c = changesOf(ops)
  if (c.trashed.has(id)) return undefined
  const op = c.created.find((o) => o.target === id)
  return op ? applyToBlock(blockOfOp(op), c) : undefined
}
