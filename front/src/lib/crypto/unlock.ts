/**
 * access/enforce-encryption-tiers — opening a level in the unlock
 * session, with a passkey or the paper card. Adding copies (set-up, a
 * backup YubiKey, the card, a new device) is `enrol.ts`.
 *
 * The server only ever served the wrapped copies; a PRF output, a card's
 * words and a raw key never leave this module.
 */
import { i18n } from '@/i18n'
import { type KeyCopy, listKeyCopies } from '../api'
import { openWithTouchId } from '../nativeUnlock'
import { fromB64url, wipe } from './bytes'
import { CryptoError } from './errors'
import { type Level, deriveKek, unwrapLevelKey } from './keys'
import { unlockAssertion } from './prf'
import { recoveryKek } from './recovery'
import { type UnlockSession, unlockSession } from './session'

/** The copies of `level`'s newest key. */
export function currentCopies(copies: KeyCopy[], level: Level): KeyCopy[] {
  const mine = copies.filter((c) => c.level === level)
  const newest = Math.max(0, ...mine.map((c) => c.keyVersion))
  return mine.filter((c) => c.keyVersion === newest)
}

export function headerOf(copy: KeyCopy) {
  return { level: copy.level, keyVersion: copy.keyVersion, keyId: copy.keyId }
}

/** One gesture opens `level` in `session`: Touch ID or Face ID when this device keeps a
 *  copy of the Secret key, else a passkey. */
export async function unlockWithPasskey(level: Level, session: UnlockSession = unlockSession): Promise<void> {
  if (!session.canUnlock(level)) throw new CryptoError('YUBIKEY_NEEDS_APP')
  const current = currentCopies(await listKeyCopies(), level)
  if (level === 'secret' && current.length > 0) {
    const raw = await openWithTouchId(current[0].keyId, i18n.t('protection:touchId.reason'))
    if (raw) return session.unlock(level, raw, current[0].keyVersion)
  }
  const copies = current.filter((c) => c.wrapper === 'passkey' && c.credentialId)
  if (copies.length === 0) throw new CryptoError('NO_KEY_COPY')
  const answer = await unlockAssertion(copies.map((c) => ({ credentialId: c.credentialId!, salt: c.salt })))
  const copy = copies.find((c) => c.credentialId === answer.credentialId)
  if (!copy) {
    wipe(answer.output)
    throw new CryptoError('NO_KEY_COPY')
  }
  try {
    const kek = await deriveKek(answer.output, fromB64url(copy.salt), level)
    const raw = await unwrapLevelKey(copy, kek, headerOf(copy))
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
  const raw = await unwrapLevelKey(copy, kek, headerOf(copy))
  await session.unlock('secret', raw, copy.keyVersion)
}
