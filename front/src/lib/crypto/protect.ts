/**
 * access/enforce-encryption-tiers — what the screens call: open a level
 * (creating its key on first use), seal a value or a file before it is
 * saved, and open one to show or copy it.
 *
 * One unlock per level at a time: two cells asking at once share the
 * same passkey prompt instead of stacking two.
 */
import { listKeyCopies } from '../api'
import { CryptoError, isCryptoError } from './errors'
import { type ClearFile, type FileEncryption, decryptFile, encryptFile } from './files'
import { type Level, generateLevelKey } from './keys'
import { type UnlockSession, type UnlockedKey, unlockSession } from './session'
import { addPasskeyCopy, currentCopies, unlockWithPasskey } from './unlock'
import { type Envelope, type RedactedValue, decryptValue, encryptValue, isEnvelope, isRedacted } from './values'

const inflight = new Map<Level, Promise<UnlockedKey>>()

/** Whether `level` has a key yet (any wrapped copy of it). */
export async function levelHasKey(level: Level): Promise<boolean> {
  return currentCopies(await listKeyCopies(), level).length > 0
}

/**
 * Create `level`'s first key, wrapped for the passkey about to answer,
 * and open the level with it. The only way to open these fields is then
 * that passkey, until a spare copy is added.
 */
async function createLevelKey(level: Level, session: UnlockSession): Promise<void> {
  const raw = generateLevelKey()
  try {
    // `addPasskeyCopy` leaves `raw` alone; `unlock` wipes it, so it goes last.
    await addPasskeyCopy(level, raw, 1, level === 'yubikey' ? 'security-key' : 'platform', session)
    await session.unlock(level, raw, 1)
  } finally {
    raw.fill(0)
  }
}

/**
 * The key of `level`, asking for the passkey gesture when the level is
 * locked. With `create`, a level that has no key yet gets one (first
 * protected value); without it, `NO_KEY_COPY`. With `fresh`, a YubiKey
 * level asks for the key even when it is still held.
 */
export function ensureUnlocked(
  level: Level,
  opts: { create?: boolean; fresh?: boolean; session?: UnlockSession } = {},
): Promise<UnlockedKey> {
  const session = opts.session ?? unlockSession
  // `fresh`: opening a YubiKey value asks for the key every time; the
  // key held from the last gesture only serves saving what was opened.
  const held = opts.fresh && level === 'yubikey' ? null : session.get(level)
  if (held) return Promise.resolve(held)
  if (!session.canUnlock(level)) return Promise.reject(new CryptoError('YUBIKEY_NEEDS_APP'))
  let p = inflight.get(level)
  if (!p) {
    p = (async () => {
      try {
        await unlockWithPasskey(level, session)
      } catch (err) {
        if (!opts.create || !isCryptoError(err, 'NO_KEY_COPY') || (await levelHasKey(level))) throw err
        await createLevelKey(level, session)
      }
      return session.require(level)
    })().finally(() => inflight.delete(level))
    inflight.set(level, p)
  }
  return p
}

/** Encrypt a cell value under `level` (opening it, creating its key on
 *  first use). The clear `value` never leaves this function. */
export async function sealValue(
  level: Level,
  value: unknown,
  preview?: string | number,
  session?: UnlockSession,
): Promise<Envelope> {
  const { key, kv } = await ensureUnlocked(level, { create: true, session })
  return encryptValue(key, { level, kv }, value, preview)
}

/** Decrypt a stored envelope (asking for the gesture when locked; a
 *  YubiKey value asks every time). */
export async function openValue(envelope: Envelope, session?: UnlockSession): Promise<unknown> {
  const { key } = await ensureUnlocked(envelope.level, { session, fresh: true })
  return decryptValue(key, envelope)
}

export async function sealFile(
  level: Level,
  file: ClearFile,
  preview?: string,
  session?: UnlockSession,
): ReturnType<typeof encryptFile> {
  const { key, kv } = await ensureUnlocked(level, { create: true, session })
  return encryptFile(key, { level, kv }, file, preview)
}

export async function openFile(
  encryption: FileEncryption,
  ciphertext: Uint8Array,
  session?: UnlockSession,
): Promise<ClearFile> {
  const { key } = await ensureUnlocked(encryption.level, { session, fresh: true })
  return decryptFile(key, encryption, ciphertext)
}

/**
 * What a reader that does not decrypt may use of a stored cell: the
 * value itself when it is ordinary, the clear hint when it is protected
 * (`undefined` without one). Mirrors the server's
 * `protected_value::cleartext`: calendars, cards, sums and filters read
 * the hint, never the ciphertext.
 */
export function cellClearValue(value: unknown): unknown {
  if (isEnvelope(value) || isRedacted(value)) return (value as Envelope | RedactedValue).preview
  return value
}

export const __test = { inflight }
