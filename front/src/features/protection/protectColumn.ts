import { ApiError, listCollectionEntries, setPropertyProtection, updateEntryValues } from '@/lib/api'
import type { Level } from '@/lib/crypto/keys'
import { ensureUnlocked, sealValue } from '@/lib/crypto/protect'
import { isEnvelope, isProtected } from '@/lib/crypto/values'
import type { Block, EntryValues } from '@/lib/types'
import { lowerProtectionProof } from './makeOrdinary'
import type { ProtectableType } from './protectionText'

/** How each converted value gets its clear hint: nobody types one per
 *  row. A date or number hint would be the value itself, so only text
 *  columns may keep their last 4 characters. */
export type BulkPreview = 'none' | 'last4'

/** A value of the column is protected at the other level: the client
 *  cannot re-encrypt it without opening it first. */
export class OtherLevelError extends Error {
  constructor() {
    super('a value is protected at another level')
    this.name = 'OtherLevelError'
  }
}

function hintFor(type: ProtectableType, value: unknown, rule: BulkPreview): string | undefined {
  if (rule !== 'last4' || type !== 'text' || typeof value !== 'string') return undefined
  const tail = value.trim().slice(-4)
  return tail ? `•••• ${tail}` : undefined
}

/**
 * access/enforce-encryption-tiers — turn an existing column protected.
 * The server raises a column only once no live entry holds a clear
 * value in it (`CLEAR_VALUES_REMAIN`), so every clear value is first
 * encrypted here and written back, then the column is raised; the
 * server erases the old clear values from history and trash in that
 * step. Values already at `level` are left alone, so running it again
 * after a failure resumes where it stopped. An entry written meanwhile
 * gets one more pass.
 */
export async function protectColumn(
  collectionId: string,
  property: { name: string; type: ProtectableType },
  level: Level,
  opts: {
    preview?: BulkPreview
    onProgress?: (done: number, total: number) => void
    /** The column's level now, when `level` protects less (YubiKey to
     *  Secret): the server asks a fresh gesture for that, taken last. */
    lowerFrom?: Level
  } = {},
): Promise<Block> {
  // One gesture up front (creating the level's key if it has none).
  await ensureUnlocked(level, { create: true })
  const encryptAll = async () => {
    const entries = await listCollectionEntries(collectionId)
    const todo: { id: string; value: unknown }[] = []
    for (const entry of entries) {
      const values = (entry.properties.values ?? {}) as EntryValues
      const v = values[property.name]
      if (v == null || v === '') continue
      if (isEnvelope(v) && v.level === level) continue
      if (isProtected(v)) throw new OtherLevelError()
      todo.push({ id: entry.id, value: v })
    }
    let done = 0
    opts.onProgress?.(done, todo.length)
    for (const { id, value } of todo) {
      const envelope = await sealValue(level, value, hintFor(property.type, value, opts.preview ?? 'none'))
      await updateEntryValues(id, { [property.name]: envelope })
      opts.onProgress?.(++done, todo.length)
    }
  }
  await encryptAll()
  const setLevel = async () =>
    opts.lowerFrom
      ? setPropertyProtection(collectionId, property.name, level, await lowerProtectionProof(opts.lowerFrom))
      : setPropertyProtection(collectionId, property.name, level)
  try {
    return await setLevel()
  } catch (err) {
    if (!(err instanceof ApiError && err.code === 'CLEAR_VALUES_REMAIN')) throw err
    await encryptAll()
    return setLevel()
  }
}
