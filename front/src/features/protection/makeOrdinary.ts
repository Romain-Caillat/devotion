import { type StepUpProof, listCollectionEntries, setPropertyProtection, stepUpOptions, updateEntryValues } from '@/lib/api'
import { CryptoError } from '@/lib/crypto/errors'
import type { Level } from '@/lib/crypto/keys'
import { ensureUnlocked } from '@/lib/crypto/protect'
import { unlockSession } from '@/lib/crypto/session'
import { type Envelope, decryptValue, isEnvelope } from '@/lib/crypto/values'
import type { Block, EntryValues } from '@/lib/types'
import { getPasskey } from '@/lib/webauthn'

/**
 * access/enforce-encryption-tiers — the fresh gesture the server asks
 * before a column's protection goes down (to ordinary, or YubiKey to
 * Secret): a session alone, stolen or not, never lowers a column. For a
 * YubiKey column the YubiKey itself must answer (the prompt offers it
 * first; the server refuses a passkey registered as anything else).
 */
export async function lowerProtectionProof(from: Level): Promise<StepUpProof> {
  const check = await stepUpOptions('lower_protection')
  const options = check.options as { publicKey?: Record<string, unknown> }
  const credential = await getPasskey(
    from === 'yubikey' ? { ...options, publicKey: { ...(options.publicKey ?? {}), hints: ['security-key'] } } : options,
  )
  return { ceremonyId: check.ceremonyId, credential }
}

/**
 * access/enforce-encryption-tiers — turn a protected column ordinary
 * again, values included: every value is decrypted on this device and
 * written back readable, and the column takes readable values again.
 *
 * Order, each step for a reason:
 * 1. open every level the column's values use, one gesture each (a
 *    YubiKey level asks for the key once, then the key held from that
 *    gesture opens every value); in a browser a YubiKey level refuses
 *    here, before anything changed;
 * 2. decrypt every value: one that does not open stops the run, still
 *    before anything changed;
 * 3. lower the column, with one more passkey gesture the server asks
 *    for (`lowerProtectionProof`): it refuses a readable value in a
 *    protected column, so this comes before the writes;
 * 4. write each value back readable.
 *
 * Stopped during step 4, the column is ordinary and the values not
 * written yet are still protected, one by one, and still open here:
 * running it again (or "Rendre ordinaire…" on one of them) finishes.
 */
export async function makeColumnOrdinary(
  collectionId: string,
  property: { name: string; protection?: Level | null },
  opts: { onProgress?: (done: number, total: number) => void } = {},
): Promise<{ collection: Block | null; entries: Block[] }> {
  const entries = await listCollectionEntries(collectionId)
  const todo: { id: string; envelope: Envelope }[] = []
  for (const entry of entries) {
    const v = ((entry.properties.values ?? {}) as EntryValues)[property.name]
    if (isEnvelope(v)) todo.push({ id: entry.id, envelope: v })
  }

  const levels = new Set<Level>(todo.map((t) => t.envelope.level))
  if (property.protection) levels.add(property.protection)
  for (const level of levels) {
    if (!unlockSession.canUnlock(level)) throw new CryptoError('YUBIKEY_NEEDS_APP')
  }
  const keys = new Map<Level, CryptoKey>()
  for (const level of levels) {
    // An empty column of a level without a key yet has nothing to open.
    if (!todo.some((t) => t.envelope.level === level)) continue
    keys.set(level, (await ensureUnlocked(level, { fresh: level === 'yubikey' })).key)
  }

  const clear: { id: string; value: unknown }[] = []
  for (const { id, envelope } of todo) {
    clear.push({ id, value: await decryptValue(keys.get(envelope.level)!, envelope) })
  }

  const collection = property.protection
    ? await setPropertyProtection(collectionId, property.name, null, await lowerProtectionProof(property.protection))
    : null
  const written: Block[] = []
  opts.onProgress?.(0, clear.length)
  for (const { id, value } of clear) {
    written.push(await updateEntryValues(id, { [property.name]: value }))
    opts.onProgress?.(written.length, clear.length)
  }
  return { collection, entries: written }
}
