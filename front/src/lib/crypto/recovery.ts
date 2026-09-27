/**
 * access/enforce-encryption-tiers — the paper recovery card.
 *
 * 24 words (BIP-39, English list: ASCII, and the first four letters of a
 * word are enough to tell it apart), that is 256 random bits and a
 * checksum that catches a typo. The words are the card's entropy; their
 * wrapping key is Argon2id(entropy, salt) then HKDF (`keys.deriveKek`).
 * The salt and the Argon2id parameters are stored with the copy.
 *
 * The card wraps `K_secret` only: YubiKey fields open with a YubiKey and
 * nothing else (decided model). The words are generated here, shown once,
 * and never stored or sent.
 */
import { argon2idAsync } from '@noble/hashes/argon2'
import { entropyToMnemonic, mnemonicToEntropy, validateMnemonic } from '@scure/bip39'
import { wordlist } from '@scure/bip39/wordlists/english'
import { type Bytes, randomBytes, wipe } from './bytes'
import { CryptoError } from './errors'
import { deriveKek } from './keys'

export interface Kdf {
  alg: 'argon2id'
  /** Memory in KiB. */
  m: number
  t: number
  p: number
}

/** 64 MiB, 3 passes: a few seconds on a phone, once per recovery. The
 *  server refuses less than 19 MiB / 2 passes. */
export const DEFAULT_KDF: Kdf = { alg: 'argon2id', m: 64 * 1024, t: 3, p: 1 }

export function generateRecoveryWords(): string[] {
  const entropy = randomBytes(32)
  try {
    return entropyToMnemonic(entropy, wordlist).split(' ')
  } finally {
    wipe(entropy)
  }
}

/** Lower-case, single spaces, as typed back from the card. */
export function normalizeWords(words: string | string[]): string {
  const list = Array.isArray(words) ? words : words.split(/\s+/)
  return list
    .map((w) => w.trim().toLowerCase())
    .filter(Boolean)
    .join(' ')
}

export function wordsAreValid(words: string | string[]): boolean {
  const phrase = normalizeWords(words)
  return phrase.split(' ').length === 24 && validateMnemonic(phrase, wordlist)
}

/** The card's wrapping key for `K_secret`. `INVALID_RECOVERY_WORDS` on a
 *  typo (the checksum), before any slow work. */
export async function recoveryKek(words: string | string[], salt: Uint8Array, kdf: Kdf): Promise<CryptoKey> {
  if (kdf.alg !== 'argon2id') throw new CryptoError('UNSUPPORTED_ENVELOPE', `kdf ${kdf.alg}`)
  if (!wordsAreValid(words)) throw new CryptoError('INVALID_RECOVERY_WORDS')
  const entropy = mnemonicToEntropy(normalizeWords(words), wordlist)
  let stretched: Bytes | null = null
  try {
    stretched = (await argon2idAsync(entropy, salt, { m: kdf.m, t: kdf.t, p: kdf.p, dkLen: 32 })) as Bytes
    return await deriveKek(stretched, salt, 'secret')
  } finally {
    wipe(entropy)
    wipe(stretched)
  }
}
