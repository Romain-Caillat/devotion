/**
 * platform/work-offline, step 4 — the one place screens write entries
 * and pages from.
 *
 * Online, each write is the direct API call it always was. Without the
 * server (or while the outbox still holds a write on the same block, so
 * a direct call would overtake it), the write goes into the account's
 * outbox instead, and the screen gets back the block as it will be:
 * shown at once, sent in order when the server answers.
 *
 * Protected columns: a value reaches here already sealed (the protect
 * dialog seals it, unlocking the level locally when needed). A clear
 * value for a protected column is refused with a message, never queued.
 */
import {
  ApiError,
  createEntry,
  createPage,
  deleteBlock,
  updateEntryValues,
  type EntryValues,
} from '@/lib/api'
import type { Block } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { servingFromVault } from '@/lib/offline/readCache'
import { whenVaultReady } from '@/lib/offline/store'
import {
  awaitsCreate,
  enqueue,
  hasPendingOn,
  OutboxNotStartedError,
  ProtectedValueError,
  type NewOutboxOp,
} from '@/lib/offline/outbox'
import { blockOfOp } from '@/lib/offline/overlay'
import { parseSchema } from '@/features/database/schema'

/** A write on these blocks goes into the outbox rather than out now. */
export function writesQueued(ids: Array<string | null | undefined>): boolean {
  if (servingFromVault()) return true
  return ids.some((id) => !!id && (hasPendingOn(id) || awaitsCreate(id)))
}

/** Columns of `collection` that hold only sealed values. */
export function protectedColumnsOf(collection: Block | null | undefined): string[] {
  if (!collection) return []
  const parsed = parseSchema(collection.properties)
  if (parsed.kind !== 'ok') return []
  return parsed.value.filter((p) => !!p.protection).map((p) => p.name)
}

async function queue(input: NewOutboxOp) {
  await whenVaultReady()
  try {
    return await enqueue(input)
  } catch (err) {
    if (err instanceof ProtectedValueError) {
      throw new ApiError(err.message, 'OFFLINE_PROTECTED_UNSEALED', undefined, undefined, undefined, {
        column: err.column,
      })
    }
    if (err instanceof OutboxNotStartedError) {
      throw new ApiError(err.message, 'OFFLINE_NOT_READY')
    }
    throw err
  }
}

function withValues(entry: Block, values: EntryValues): Block {
  const next = { ...((entry.properties.values as EntryValues | undefined) ?? {}) }
  for (const [cell, value] of Object.entries(values)) {
    if (value === null) delete next[cell]
    else next[cell] = value
  }
  return { ...entry, properties: { ...entry.properties, values: next } }
}

/**
 * Change cells of `entry`. Queued, each cell carries the value it was
 * edited on (`base`), so the server can keep the one it overwrites.
 */
export async function saveEntryValues(
  entry: Block,
  values: EntryValues,
  opts: { collection?: Block | null } = {},
): Promise<Block> {
  if (!writesQueued([entry.id, entry.parentId])) return updateEntryValues(entry.id, values)
  const current = (entry.properties.values as EntryValues | undefined) ?? {}
  const base: Record<string, unknown> = {}
  for (const cell of Object.keys(values)) base[cell] = current[cell] ?? null
  await queue({
    kind: 'setCells',
    target: entry.id,
    values,
    base,
    protectedColumns: protectedColumnsOf(opts.collection),
    label: blockTitle(entry, ''),
  })
  return withValues(entry, values)
}

/** Create an entry in `collection` (from `viewId`, prefilled online). */
export async function createEntryIn(
  collection: Block,
  body: { title?: string; values?: EntryValues } = {},
  viewId?: string,
): Promise<Block> {
  if (!writesQueued([collection.id])) return createEntry(collection.id, body, viewId)
  const op = await queue({
    kind: 'createEntry',
    parent: collection.id,
    ...(body.title !== undefined ? { title: body.title } : {}),
    ...(body.values ? { values: body.values } : {}),
    protectedColumns: protectedColumnsOf(collection),
    label: body.title ?? '',
  })
  return blockOfOp(op)
}

/** Create a page, at the top level or under `parentId`. */
export async function createPageIn(parentId?: string): Promise<Block> {
  if (!writesQueued([parentId])) return createPage(parentId ? { parentId } : {})
  const op = await queue({ kind: 'createPage', ...(parentId ? { parent: parentId } : {}) })
  return blockOfOp(op)
}

/** Put a block in the trash. */
export async function trashBlock(block: Pick<Block, 'id'> & Partial<Pick<Block, 'parentId' | 'properties'>>): Promise<void> {
  if (!writesQueued([block.id])) return deleteBlock(block.id)
  const label = block.properties && typeof block.properties.title === 'string' ? block.properties.title : ''
  await queue({ kind: 'trash', target: block.id, label })
}
