/**
 * platform/work-offline, step 2 — the one-time move of the local copies
 * step 1 kept in localStorage into the account's vault:
 * - kept versions      `devotion:kept:<user>`            → `kept`
 * - titles and bodies  `devotion:pending-edits:<user>`   → `outbox`
 * - live page bodies   `devotion:live-doc:<user>:<page>` → `live_docs`
 *   (+ `devotion:live-doc-since:<user>`, when each was first kept)
 *
 * A localStorage key is removed only once everything it held is written
 * to the vault: a failure leaves it for the next sign-in to move.
 */
import { editToRecord, outboxIdOf, type PendingEdit } from '../saveQueue'
import type { KeptVersion } from './kept'
import type { LiveDocRecord } from '../liveBody'
import type { Vault } from './store'

function fromBase64(text: string): Uint8Array {
  const s = atob(text)
  const out = new Uint8Array(s.length)
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i)
  return out
}

function readJson(key: string): unknown {
  try {
    const raw = localStorage.getItem(key)
    return raw ? (JSON.parse(raw) as unknown) : null
  } catch {
    return null
  }
}

function remove(key: string) {
  try {
    localStorage.removeItem(key)
  } catch {
    // Storage blocked: nothing more to move either.
  }
}

async function putIfAbsent<T>(vault: Vault, store: 'kept' | 'outbox' | 'live_docs', id: string, value: T) {
  if ((await vault.get(store, id)) !== undefined) return
  await vault.put(store, id, value)
}

export async function migrateLocalStorage(userId: string, vault: Vault): Promise<void> {
  if (typeof localStorage === 'undefined') return

  const keptKey = `devotion:kept:${userId}`
  const kept = readJson(keptKey)
  if (Array.isArray(kept)) {
    for (const v of kept as KeptVersion[]) {
      if (v && typeof v.id === 'string') await putIfAbsent(vault, 'kept', v.id, v)
    }
    remove(keptKey)
  } else if (kept !== null) remove(keptKey)

  const editsKey = `devotion:pending-edits:${userId}`
  const edits = readJson(editsKey)
  if (edits && typeof edits === 'object') {
    for (const edit of Object.values(edits as Record<string, PendingEdit>)) {
      if (!edit || typeof edit.blockId !== 'string') continue
      if (edit.field !== 'title' && edit.field !== 'content') continue
      await putIfAbsent(vault, 'outbox', outboxIdOf(edit.blockId, edit.field), editToRecord(edit))
    }
    remove(editsKey)
  }

  const prefix = `devotion:live-doc:${userId}:`
  const sinceKey = `devotion:live-doc-since:${userId}`
  const since = (readJson(sinceKey) ?? {}) as Record<string, number>
  const docKeys: string[] = []
  try {
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i)
      if (k?.startsWith(prefix)) docKeys.push(k)
    }
  } catch {
    return
  }
  for (const k of docKeys) {
    const pageId = k.slice(prefix.length)
    let state: Uint8Array
    try {
      state = fromBase64(localStorage.getItem(k) ?? '')
    } catch {
      continue
    }
    const at = typeof since[pageId] === 'number' ? since[pageId] : Date.now()
    const record: LiveDocRecord = { state, pending: true, since: at, savedAt: at }
    await putIfAbsent(vault, 'live_docs', pageId, record)
    remove(k)
  }
  remove(sinceKey)
}
