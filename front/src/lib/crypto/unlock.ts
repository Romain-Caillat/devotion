/**
 * access/enforce-encryption-tiers — the flows that tie the pieces
 * together: open a level with a passkey or the paper card, and add a
 * wrapped copy of a level key for a passkey or for the card.
 *
 * The server only ever receives wrapped copies (`POST /api/keys`) and a
 * step-up proof; a PRF output, a card's words and a raw key never leave
 * this module.
 */
import {
  type KeyCopy,
  type StepUpProof,
  addKeyCopy,
  listKeyCopies,
  stepUpOptions,
} from '../api'
import { b64url, fromB64url, wipe } from './bytes'
import { CryptoError } from './errors'
import { type Level, deriveKek, keyIdOf, newSalt, unwrapLevelKey, wrapLevelKey } from './keys'
import { type AuthenticatorKind, stepUpWithPrf, unlockAssertion } from './prf'
import { DEFAULT_KDF, type Kdf, recoveryKek } from './recovery'
import { type UnlockSession, unlockSession } from './session'

/** The copies of `level`'s newest key. */
export function currentCopies(copies: KeyCopy[], level: Level): KeyCopy[] {
  const mine = copies.filter((c) => c.level === level)
  const newest = Math.max(0, ...mine.map((c) => c.keyVersion))
  return mine.filter((c) => c.keyVersion === newest)
}

function header(copy: KeyCopy) {
  return { level: copy.level, keyVersion: copy.keyVersion, keyId: copy.keyId }
}

/** One passkey gesture opens `level` in `session`. */
export async function unlockWithPasskey(level: Level, session: UnlockSession = unlockSession): Promise<void> {
  if (!session.canUnlock(level)) throw new CryptoError('YUBIKEY_NEEDS_APP')
  const copies = currentCopies(await listKeyCopies(), level).filter((c) => c.wrapper === 'passkey' && c.credentialId)
  if (copies.length === 0) throw new CryptoError('NO_KEY_COPY')
  const answer = await unlockAssertion(copies.map((c) => ({ credentialId: c.credentialId!, salt: c.salt })))
  const copy = copies.find((c) => c.credentialId === answer.credentialId)
  if (!copy) {
    wipe(answer.output)
    throw new CryptoError('NO_KEY_COPY')
  }
  try {
    const kek = await deriveKek(answer.output, fromB64url(copy.salt), level)
    const raw = await unwrapLevelKey(copy, kek, header(copy))
    await session.unlock(level, raw, copy.keyVersion)
  } finally {
    wipe(answer.output)
  }
}

/** The paper card opens the Secret level (never the YubiKey one). */
export async function unlockWithRecoveryWords(words: string | string[], session: UnlockSession = unlockSession): Promise<void> {
  const copy = currentCopies(await listKeyCopies(), 'secret').find((c) => c.wrapper === 'recovery' && c.kdf)
  if (!copy) throw new CryptoError('NO_KEY_COPY')
  const kek = await recoveryKek(words, fromB64url(copy.salt), copy.kdf!)
  const raw = await unwrapLevelKey(copy, kek, header(copy))
  await session.unlock('secret', raw, copy.keyVersion)
}

/**
 * Wrap `rawKey` (version `keyVersion` of `level`) for the passkey the
 * person is about to touch: one gesture both proves the step-up and gives
 * the PRF output. `PRF_UNAVAILABLE` (and nothing sent) when that passkey
 * cannot open secrets. The caller keeps ownership of `rawKey`.
 */
export async function addPasskeyCopy(
  level: Level,
  rawKey: Uint8Array,
  keyVersion: number,
  authenticator: AuthenticatorKind,
  session: UnlockSession = unlockSession,
): Promise<KeyCopy> {
  // K_yubikey never sits in a browser page's memory, and is wrapped for a
  // security key only.
  if (!session.canUnlock(level)) throw new CryptoError('YUBIKEY_NEEDS_APP')
  if (level === 'yubikey' && authenticator !== 'security-key') {
    throw new CryptoError('NOT_A_SECURITY_KEY')
  }
  const salt = newSalt()
  const challenge = await stepUpOptions('manage_keys')
  const { proof, output, attachment } = await stepUpWithPrf(
    challenge.ceremonyId,
    challenge.options as Record<string, unknown>,
    salt,
    { securityKey: authenticator === 'security-key' },
  )
  try {
    // The person may touch Face ID instead of the key: this device's own
    // passkey is never a security key. (A phone reached by QR code also
    // reports `cross-platform`: not caught here.)
    if (authenticator === 'security-key' && attachment === 'platform') {
      throw new CryptoError('NOT_A_SECURITY_KEY')
    }
    const keyId = await keyIdOf(rawKey)
    const kek = await deriveKek(output, salt, level)
    const wrapped = await wrapLevelKey(rawKey, kek, { level, keyVersion, keyId })
    return await addKeyCopy({
      level,
      keyVersion,
      keyId,
      wrapper: { kind: 'passkey', authenticator },
      salt: b64url(salt),
      ...wrapped,
      stepUp: proof as unknown as StepUpProof,
    })
  } finally {
    wipe(output)
  }
}

/** Wrap `K_secret` for the paper card whose `words` were just shown. */
export async function addRecoveryCopy(
  rawKey: Uint8Array,
  keyVersion: number,
  words: string[],
  stepUp: StepUpProof,
  kdf: Kdf = DEFAULT_KDF,
): Promise<KeyCopy> {
  const salt = newSalt()
  const keyId = await keyIdOf(rawKey)
  const kek = await recoveryKek(words, salt, kdf)
  const wrapped = await wrapLevelKey(rawKey, kek, { level: 'secret', keyVersion, keyId })
  return addKeyCopy({
    level: 'secret',
    keyVersion,
    keyId,
    wrapper: { kind: 'recovery', kdf },
    salt: b64url(salt),
    ...wrapped,
    stepUp,
  })
}
