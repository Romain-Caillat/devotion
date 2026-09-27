/**
 * access/enforce-encryption-tiers — the two level keys and their wrapped
 * copies.
 *
 * - A level key (`K_secret`, `K_yubikey`) is 32 random bytes made here,
 *   never sent in clear. Its public `keyId` (HKDF, 16 bytes) is the same
 *   on every copy, so the server can tell two copies of one key apart
 *   from two different keys.
 * - A copy is the key under AES-256-GCM with a key-encryption key (KEK)
 *   derived by HKDF-SHA256 from a secret only the owner can produce: a
 *   passkey's PRF output (`prf.ts`) or the paper card's Argon2id output
 *   (`recovery.ts`). The AAD binds the copy's header (level, version,
 *   key id), so the server cannot pass a copy off as another level's.
 * - Once unwrapped, a key becomes a **non-extractable** `CryptoKey`
 *   (`importDataKey`): script on the page can use it while the session
 *   is open, but cannot read it out. The raw bytes exist only for the
 *   moment of wrapping or unwrapping, then are wiped.
 */
import { type Bytes, b64url, concat, fromB64url, randomBytes, utf8, own, wipe } from './bytes'
import { CryptoError } from './errors'

export type Level = 'secret' | 'yubikey'
export const LEVELS: readonly Level[] = ['secret', 'yubikey']
export const WRAP_ALG = 'A256GCM'
const KEY_BYTES = 32

/** What a copy says about the key it holds (sent to the server). */
export interface CopyHeader {
  level: Level
  keyVersion: number
  keyId: string
}

/** A wrapped key as stored: `iv` and `ct` in base64url. */
export interface WrappedKey {
  alg: typeof WRAP_ALG
  iv: string
  ct: string
}

export function generateLevelKey(): Bytes {
  return randomBytes(KEY_BYTES)
}

async function hkdf(ikm: Uint8Array, salt: Uint8Array, info: string | Uint8Array, bytes: number): Promise<Bytes> {
  const base = await crypto.subtle.importKey('raw', own(ikm), 'HKDF', false, ['deriveBits'])
  const bits = await crypto.subtle.deriveBits(
    { name: 'HKDF', hash: 'SHA-256', salt: own(salt), info: typeof info === 'string' ? utf8(info) : own(info) },
    base,
    bytes * 8,
  )
  return new Uint8Array(bits)
}

/** Public fingerprint of a level key. */
export async function keyIdOf(rawKey: Uint8Array): Promise<string> {
  return b64url(await hkdf(rawKey, new Uint8Array(0), 'devotion/key-id/v1', 16))
}

/**
 * The key that wraps `level`'s key, from an owner-held secret (PRF or
 * Argon2id output) and the copy's public salt. Distinct per level, so a
 * PRF output that opens the Secret copy never opens a YubiKey copy.
 */
export async function deriveKek(secret: Uint8Array, salt: Uint8Array, level: Level): Promise<CryptoKey> {
  const raw = await hkdf(secret, salt, `devotion/k-${level}/v1`, KEY_BYTES)
  try {
    return await crypto.subtle.importKey('raw', raw, 'AES-GCM', false, ['encrypt', 'decrypt'])
  } finally {
    wipe(raw)
  }
}

function copyAad(h: CopyHeader): Bytes {
  return utf8(`devotion/wrap/v1|${h.level}|${h.keyVersion}|${h.keyId}`)
}

/** Wrap a raw level key under `kek`. `iv` is for test vectors only. */
export async function wrapLevelKey(
  rawKey: Uint8Array,
  kek: CryptoKey,
  header: CopyHeader,
  iv: Bytes = randomBytes(12),
): Promise<WrappedKey> {
  const ct = await crypto.subtle.encrypt(
    { name: 'AES-GCM', iv, additionalData: copyAad(header) },
    kek,
    own(rawKey),
  )
  return { alg: WRAP_ALG, iv: b64url(iv), ct: b64url(new Uint8Array(ct)) }
}

/**
 * The raw key inside a copy. The caller wipes it once used (turn it into
 * a session key with `importDataKey`, or re-wrap it). `WRONG_KEY` when
 * `kek` does not open it or the header was changed.
 */
export async function unwrapLevelKey(copy: WrappedKey, kek: CryptoKey, header: CopyHeader): Promise<Bytes> {
  if (copy.alg !== WRAP_ALG) throw new CryptoError('UNSUPPORTED_ENVELOPE', `alg ${copy.alg}`)
  let raw: ArrayBuffer
  try {
    raw = await crypto.subtle.decrypt(
      { name: 'AES-GCM', iv: fromB64url(copy.iv), additionalData: copyAad(header) },
      kek,
      fromB64url(copy.ct),
    )
  } catch {
    throw new CryptoError('WRONG_KEY', 'the copy does not open with this secret')
  }
  const key = new Uint8Array(raw)
  if (key.length !== KEY_BYTES || (await keyIdOf(key)) !== header.keyId) {
    wipe(key)
    throw new CryptoError('WRONG_KEY', 'the copy holds another key')
  }
  return key
}

/** A level key as a non-extractable AES-GCM key for values and files. */
export async function importDataKey(rawKey: Uint8Array): Promise<CryptoKey> {
  return crypto.subtle.importKey('raw', own(rawKey), 'AES-GCM', false, ['encrypt', 'decrypt'])
}

/** A random salt for a new copy (the PRF input, or the KDF salt). */
export function newSalt(): Bytes {
  return randomBytes(32)
}

export const __test = { hkdf, concat }
