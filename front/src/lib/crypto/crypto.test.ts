/**
 * access/enforce-encryption-tiers — the primitives against published
 * vectors, and our formats against known answers computed with Node's
 * `createCipheriv` / `hkdfSync` (a separate code path from WebCrypto):
 * a wrong primitive, a wrong AAD or a wrong derivation label fails here,
 * not in a round-trip that would agree with itself.
 */
import { describe, expect, it } from 'vitest'
import { argon2id } from '@noble/hashes/argon2'
import { b64url, fromB64url } from './bytes'
import { isCryptoError } from './errors'
import { decryptFile, encryptFile } from './files'
import { __test, deriveKek, importDataKey, keyIdOf, unwrapLevelKey, wrapLevelKey } from './keys'
import { generateRecoveryWords, recoveryKek, wordsAreValid } from './recovery'
import { decryptValue, encryptValue } from './values'

const hex = (s: string) => new Uint8Array(s.match(/../g)!.map((b) => parseInt(b, 16)))
const toHex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('')
const filled = (n: number, v: number) => new Uint8Array(n).fill(v)
const seq = (n: number) => Uint8Array.from({ length: n }, (_, i) => i)

async function rejectsWith(p: Promise<unknown>, code: string) {
  const err = await p.then(() => null, (e: unknown) => e)
  expect(isCryptoError(err) && err.code).toBe(code)
}

describe('published vectors', () => {
  it('HKDF-SHA256, RFC 5869 test case 1', async () => {
    const okm = await __test.hkdf(filled(22, 0x0b), hex('000102030405060708090a0b0c'), hex('f0f1f2f3f4f5f6f7f8f9'), 42)
    expect(toHex(okm)).toBe(
      '3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865',
    )
  })

  it('Argon2id, RFC 9106 section 5.3', () => {
    const tag = argon2id(filled(32, 0x01), filled(16, 0x02), {
      m: 32,
      t: 3,
      p: 4,
      dkLen: 32,
      key: filled(8, 0x03),
      personalization: filled(12, 0x04),
    })
    expect(toHex(tag)).toBe('0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659')
  })

  it('BIP-39: 32 zero bytes are "abandon" x23 then "art"', () => {
    expect(wordsAreValid([...Array(23).fill('abandon'), 'art'])).toBe(true)
    expect(wordsAreValid([...Array(23).fill('abandon'), 'zoo'])).toBe(false)
  })
})

describe('our formats, known answers', () => {
  it('a value envelope', async () => {
    const key = await importDataKey(seq(32))
    const env = await encryptValue(key, { level: 'secret', kv: 1 }, 'FR76 3000 6000 0112 3456 7890 189', '…189', seq(12))
    expect(env).toEqual({
      v: 1,
      level: 'secret',
      alg: 'A256GCM',
      kv: 1,
      iv: b64url(seq(12)),
      ct: 'ZUSELPPF8Su9cbe9gdlITbPntgbQSGtJDkfSvSRZIIM5KYyQ59jz7LUxtjVCYcOrJ3zz',
      preview: '…189',
    })
    expect(await decryptValue(key, env)).toBe('FR76 3000 6000 0112 3456 7890 189')
  })

  it('a wrapped key copy and its key id', async () => {
    const raw = filled(32, 0x2a)
    const keyId = await keyIdOf(raw)
    expect(keyId).toBe('sqODAW1rFtxmcq71_P_6Cg')
    const kek = await deriveKek(filled(32, 7), filled(32, 9), 'secret')
    const header = { level: 'secret' as const, keyVersion: 1, keyId }
    const copy = await wrapLevelKey(raw, kek, header, filled(12, 12))
    expect(copy.ct).toBe('fbLV4JPYsKMF1vL0kPy1Z6xtag3sWh7yKtVNHWppdrIZs6c_7Xt7xHppeWvoF7ZW')
    expect(Array.from(await unwrapLevelKey(copy, kek, header))).toEqual(Array.from(raw))
  })
})

describe('refusals', () => {
  it('a copy opens only with its own secret, level and header', async () => {
    const raw = filled(32, 0x2a)
    const keyId = await keyIdOf(raw)
    const header = { level: 'secret' as const, keyVersion: 1, keyId }
    const kek = await deriveKek(filled(32, 7), filled(32, 9), 'secret')
    const copy = await wrapLevelKey(raw, kek, header)
    await rejectsWith(unwrapLevelKey(copy, await deriveKek(filled(32, 8), filled(32, 9), 'secret'), header), 'WRONG_KEY')
    // The same PRF output derives another key for the other level.
    await rejectsWith(unwrapLevelKey(copy, await deriveKek(filled(32, 7), filled(32, 9), 'yubikey'), header), 'WRONG_KEY')
    await rejectsWith(unwrapLevelKey(copy, kek, { ...header, keyVersion: 2 }), 'WRONG_KEY')
  })

  it('an altered value or a value moved to another level does not open', async () => {
    const key = await importDataKey(seq(32))
    const env = await encryptValue(key, { level: 'secret', kv: 1 }, 42)
    const bytes = fromB64url(env.ct)
    bytes[0] ^= 1
    await rejectsWith(decryptValue(key, { ...env, ct: b64url(bytes) }), 'WRONG_KEY')
    await rejectsWith(decryptValue(key, { ...env, level: 'yubikey' }), 'WRONG_KEY')
    await rejectsWith(decryptValue(key, { ...env, kv: 2 }), 'WRONG_KEY')
    await rejectsWith(decryptValue(await importDataKey(filled(32, 1)), env), 'WRONG_KEY')
  })

  it('an unlocked key cannot be read out of the page', async () => {
    const key = await importDataKey(seq(32))
    await expect(crypto.subtle.exportKey('raw', key)).rejects.toBeTruthy()
  })
})

describe('files', () => {
  it('round-trips name, type and bytes, none of them readable in the upload', async () => {
    const key = await importDataKey(seq(32))
    const bytes = new TextEncoder().encode('%PDF-1.7 passport scan')
    const { encryption, ciphertext } = await encryptFile(
      key,
      { level: 'secret', kv: 1 },
      { name: 'passeport-romain.pdf', type: 'application/pdf', bytes },
      'expire 2031',
    )
    expect(encryption).toMatchObject({ v: 1, level: 'secret', alg: 'A256GCM', kv: 1, preview: 'expire 2031' })
    expect('ct' in encryption).toBe(false)
    const text = new TextDecoder('latin1').decode(ciphertext)
    expect(text).not.toContain('passeport')
    expect(text).not.toContain('PDF')
    const back = await decryptFile(key, encryption, ciphertext)
    expect([back.name, back.type]).toEqual(['passeport-romain.pdf', 'application/pdf'])
    expect(Array.from(back.bytes)).toEqual(Array.from(bytes))
  })
})

describe('recovery card', () => {
  const kdf = { alg: 'argon2id' as const, m: 64, t: 2, p: 1 }

  it('24 fresh words wrap and unwrap the Secret key; a typo is caught first', async () => {
    const words = generateRecoveryWords()
    expect(words).toHaveLength(24)
    expect(wordsAreValid(words)).toBe(true)
    const raw = filled(32, 0x2a)
    const header = { level: 'secret' as const, keyVersion: 1, keyId: await keyIdOf(raw) }
    const salt = filled(32, 5)
    const copy = await wrapLevelKey(raw, await recoveryKek(words, salt, kdf), header)
    // Typed back in capitals with extra spaces: same card.
    const typed = '  ' + words.join('   ').toUpperCase()
    expect(Array.from(await unwrapLevelKey(copy, await recoveryKek(typed, salt, kdf), header))).toEqual(Array.from(raw))
    // A changed word the checksum catches (a few in 256 slip through).
    const typo = [...words]
    for (const w of ['zoo', 'zone', 'zero', 'youth', 'wrist']) {
      typo[3] = w
      if (!wordsAreValid(typo)) break
    }
    await rejectsWith(recoveryKek(typo, salt, kdf), 'INVALID_RECOVERY_WORDS')
  })
})
