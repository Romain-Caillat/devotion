/**
 * access/enforce-encryption-tiers — a protected attached file.
 *
 * The upload's bytes are the ciphertext; the rest of the envelope
 * (`{v, level, alg, kv, iv, preview?}`) goes in the `encryption` part of
 * the upload and is kept by the server in `files.encryption`. The real
 * name and type travel **inside** the ciphertext (the server stores a
 * neutral `protected.bin`):
 *
 * ```
 * plaintext = u32 big-endian header length || header JSON {name, type} || bytes
 * ```
 */
import { type Bytes, b64url, concat, fromB64url, fromUtf8, randomBytes, utf8 } from './bytes'
import { CryptoError } from './errors'
import type { Level } from './keys'
import { ENVELOPE_VERSION, VALUE_ALG } from './values'

export interface FileEncryption {
  v: typeof ENVELOPE_VERSION
  level: Level
  alg: typeof VALUE_ALG
  kv: number
  iv: string
  preview?: string
}

export interface ClearFile {
  name: string
  type: string
  bytes: Uint8Array
}

function fileAad(level: Level, kv: number): Bytes {
  return utf8(`devotion/file/v${ENVELOPE_VERSION}|${level}|${kv}`)
}

export async function encryptFile(
  key: CryptoKey,
  header: { level: Level; kv: number },
  file: ClearFile,
  preview?: string,
  iv: Bytes = randomBytes(12),
): Promise<{ encryption: FileEncryption; ciphertext: Bytes }> {
  const meta = utf8(JSON.stringify({ name: file.name, type: file.type }))
  const len = new Uint8Array(4)
  new DataView(len.buffer).setUint32(0, meta.length, false)
  const ct = await crypto.subtle.encrypt(
    { name: 'AES-GCM', iv, additionalData: fileAad(header.level, header.kv) },
    key,
    concat(len, meta, file.bytes),
  )
  const encryption: FileEncryption = {
    v: ENVELOPE_VERSION,
    level: header.level,
    alg: VALUE_ALG,
    kv: header.kv,
    iv: b64url(iv),
  }
  if (preview) encryption.preview = preview
  return { encryption, ciphertext: new Uint8Array(ct) }
}

export async function decryptFile(key: CryptoKey, encryption: FileEncryption, ciphertext: Uint8Array): Promise<ClearFile> {
  if (encryption.v !== ENVELOPE_VERSION || encryption.alg !== VALUE_ALG) {
    throw new CryptoError('UNSUPPORTED_ENVELOPE', `v${encryption.v} ${encryption.alg}`)
  }
  let plain: Uint8Array
  try {
    plain = new Uint8Array(
      await crypto.subtle.decrypt(
        { name: 'AES-GCM', iv: fromB64url(encryption.iv), additionalData: fileAad(encryption.level, encryption.kv) },
        key,
        new Uint8Array(ciphertext),
      ),
    )
  } catch {
    throw new CryptoError('WRONG_KEY', 'the file does not open with this key')
  }
  const len = new DataView(plain.buffer, plain.byteOffset, 4).getUint32(0, false)
  const meta = JSON.parse(fromUtf8(plain.subarray(4, 4 + len))) as { name: string; type: string }
  return { name: meta.name, type: meta.type, bytes: plain.slice(4 + len) }
}
