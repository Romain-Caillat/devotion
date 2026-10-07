import type { Citation } from '@/lib/questions'
import { requestKey } from '@/lib/offline/readCache'
import { currentVault, deviceSlotActive, whenVaultReady, type Vault } from '@/lib/offline/store'

/**
 * intelligence/cache-model-calls — the last answer of a pinned question,
 * kept in the reader's own sealed vault so that opening the app again
 * does not pay the model again. A day's answer is shown with its time;
 * the first display of a new day, or Refresh, asks again.
 *
 * - Only the account's vault: never a paired wall's, never without one
 *   (private window): the widget then keeps its answer for the tab only.
 * - The record names every block read for it (`blockIds`: the server's
 *   `sources`, cited or not, plus the citations): the vault refuses it,
 *   and purges it later, when one of their databases is set to keep
 *   nothing on this device. Sign-out wipes it with the
 *   rest of what was read (`meta` is a read-cache store).
 * - The id is a hash: the question never shows in clear among the ids.
 */

export interface KeptAnswer {
  text: string
  citations: Citation[]
  /** When it was answered (ms). */
  at: number
}

interface KeptRecord extends KeptAnswer {
  blockIds: string[]
}

/** How long a read waits for the vault before the widget asks anyway. */
const VAULT_WAIT_MS = 1_500

async function vault(): Promise<Vault | null> {
  if (deviceSlotActive()) return null
  const timeout = new Promise<null>((resolve) => setTimeout(() => resolve(null), VAULT_WAIT_MS))
  const ready = await Promise.race([whenVaultReady().catch(() => null), timeout])
  if (deviceSlotActive()) return null
  return ready ?? currentVault()
}

const recordId = (widgetId: string, question: string) => requestKey('question-answer', widgetId, question)

/** The kept answer of this pinned question, if any. */
export async function readKeptAnswer(widgetId: string, question: string): Promise<KeptAnswer | null> {
  try {
    const v = await vault()
    if (!v) return null
    const kept = await v.get<KeptRecord>('meta', await recordId(widgetId, question))
    if (!kept || typeof kept.text !== 'string' || typeof kept.at !== 'number') return null
    return { text: kept.text, citations: Array.isArray(kept.citations) ? kept.citations : [], at: kept.at }
  } catch {
    return null
  }
}

/** Keep a finished answer (never a partial or failed one). `sources`:
 *  every block the server says was read for it. */
export async function keepAnswer(
  widgetId: string,
  question: string,
  answer: KeptAnswer,
  sources: string[],
): Promise<void> {
  try {
    const v = await vault()
    if (!v) return
    const blockIds = [
      ...new Set([...sources, ...answer.citations.flatMap((c) => (c.databaseId ? [c.id, c.databaseId] : [c.id]))]),
    ]
    await v.put<KeptRecord>('meta', await recordId(widgetId, question), { ...answer, blockIds })
  } catch {
    // Unwritable vault: the tab's memory still holds it.
  }
}

/** True when `at` falls on today's local date. */
export function answeredToday(at: number, now: number = Date.now()): boolean {
  const a = new Date(at)
  const n = new Date(now)
  return a.getFullYear() === n.getFullYear() && a.getMonth() === n.getMonth() && a.getDate() === n.getDate()
}
