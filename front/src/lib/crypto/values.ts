/**
 * access/enforce-encryption-tiers — a protected property value.
 *
 * ```json
 * { "v": 1, "level": "secret", "alg": "A256GCM", "kv": 1,
 *   "iv": "…", "ct": "…", "preview": "…4521" }
 * ```
 *
 * `ct` is AES-256-GCM of the value's JSON under the level key; the AAD
 * binds the header (`v`, `level`, `kv`). `preview` is the clear hint the
 * person chose, the only part the server can read (search, index,
 * calendars, keyless devices). The server validates this shape
 * (`back/src/services/protected_value.rs`) and never decrypts.
 *
 * A caller holding no key (restricted device, guest link) receives
 * `{ v, level, preview?, redacted: true }` instead.
 */
import { type Bytes, b64url, fromB64url, fromUtf8, randomBytes, utf8 } from './bytes'
import { CryptoError } from './errors'
import type { Level } from './keys'

export const ENVELOPE_VERSION = 1
export const VALUE_ALG = 'A256GCM'

export interface Envelope {
  v: typeof ENVELOPE_VERSION
  level: Level
  alg: typeof VALUE_ALG
  /** Version of the level key it is encrypted under. */
  kv: number
  iv: string
  ct: string
  preview?: string | number
}

export interface RedactedValue {
  v: number
  level: Level
  preview?: string | number
  redacted: true
}

export function isEnvelope(value: unknown): value is Envelope {
  return typeof value === 'object' && value !== null && 'ct' in value
}

export function isRedacted(value: unknown): value is RedactedValue {
  return typeof value === 'object' && value !== null && (value as { redacted?: unknown }).redacted === true
}

/** Whether a stored cell is protected (whether or not we can open it). */
export function isProtected(value: unknown): value is Envelope | RedactedValue {
  return isEnvelope(value) || isRedacted(value)
}

/** The clear hint of a protected cell, or `undefined`. */
export function previewOf(value: Envelope | RedactedValue): string | number | undefined {
  return value.preview
}

export function valueAad(level: Level, kv: number, v: number = ENVELOPE_VERSION): Bytes {
  return utf8(`devotion/value/v${v}|${level}|${kv}`)
}

/**
 * Encrypt a cell value (any JSON) under `key`, the unlocked key of
 * `level` at version `kv`. `iv` is for test vectors only.
 */
export async function encryptValue(
  key: CryptoKey,
  header: { level: Level; kv: number },
  value: unknown,
  preview?: string | number,
  iv: Bytes = randomBytes(12),
): Promise<Envelope> {
  const ct = await crypto.subtle.encrypt(
    { name: 'AES-GCM', iv, additionalData: valueAad(header.level, header.kv) },
    key,
    utf8(JSON.stringify(value)),
  )
  const out: Envelope = {
    v: ENVELOPE_VERSION,
    level: header.level,
    alg: VALUE_ALG,
    kv: header.kv,
    iv: b64url(iv),
    ct: b64url(new Uint8Array(ct)),
  }
  if (preview !== undefined && preview !== '') out.preview = preview
  return out
}

export async function decryptValue(key: CryptoKey, envelope: Envelope): Promise<unknown> {
  if (envelope.v !== ENVELOPE_VERSION || envelope.alg !== VALUE_ALG) {
    throw new CryptoError('UNSUPPORTED_ENVELOPE', `v${envelope.v} ${envelope.alg}`)
  }
  let plain: ArrayBuffer
  try {
    plain = await crypto.subtle.decrypt(
      { name: 'AES-GCM', iv: fromB64url(envelope.iv), additionalData: valueAad(envelope.level, envelope.kv) },
      key,
      fromB64url(envelope.ct),
    )
  } catch {
    throw new CryptoError('WRONG_KEY', 'the value does not open with this key')
  }
  return JSON.parse(fromUtf8(new Uint8Array(plain)))
}
