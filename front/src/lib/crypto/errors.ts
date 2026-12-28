/**
 * access/enforce-encryption-tiers — what can go wrong on the client, by
 * code. The interface shows `errors:crypto.<code>` (French and English
 * in `i18n/locales/{fr,en}/errors.json`); the English message is for logs.
 */
import { i18n } from '@/i18n'

export type CryptoErrorCode =
  /** The passkey answered without a PRF output: it cannot open secrets. */
  | 'PRF_UNAVAILABLE'
  /** No wrapped copy of this key opens with what was offered. */
  | 'NO_KEY_COPY'
  /** Decryption failed: wrong key, or the data was altered. */
  | 'WRONG_KEY'
  /** YubiKey fields open only in the installed app, never the browser. */
  | 'YUBIKEY_NEEDS_APP'
  /** The YubiKey key is wrapped for a security key only. */
  | 'NOT_A_SECURITY_KEY'
  /** The level is locked: unlock it first. */
  | 'LOCKED'
  /** The recovery words are not a valid card (typo, missing word). */
  | 'INVALID_RECOVERY_WORDS'
  /** This envelope's format, level or algorithm is not one we read. */
  | 'UNSUPPORTED_ENVELOPE'
  /** The passkey touched already opens every level offered to it. */
  | 'ALREADY_HAS_COPY'
  /** Another passkey answered than the one just registered. */
  | 'WRONG_PASSKEY'
  /** Protection is already set up on this account. */
  | 'ALREADY_SET_UP'
  /** A backup YubiKey was registered, but did not receive the keys. */
  | 'REGISTERED_WITHOUT_KEYS'
  /** The "backup YubiKey" registered is not a YubiKey: it got no key. */
  | 'REGISTERED_NOT_A_YUBIKEY'
  /** Mac app: no YubiKey plugged in, or several. */
  | 'YUBIKEY_NOT_FOUND'
  | 'YUBIKEY_PIN_WRONG'
  /** Blocked, or too few tries left to risk one. */
  | 'YUBIKEY_PIN_LOCKED'
  | 'YUBIKEY_NO_PIN'
  /** Not touched in time. */
  | 'YUBIKEY_NO_ANSWER'
  | 'YUBIKEY_FAILED'
  /** This Mac cannot keep a Touch ID copy. */
  | 'TOUCH_ID_UNAVAILABLE'
  /** iPhone app: no Face ID copy of the Secret key here yet. */
  | 'FACE_ID_NOT_SET_UP'
  /** iPhone app: Face ID did not open the copy, or cannot be used. */
  | 'FACE_ID_UNAVAILABLE'
  /** iPhone app: the system refuses it the passkeys and YubiKeys. */
  | 'PASSKEY_NOT_ON_IPHONE'

export class CryptoError extends Error {
  readonly code: CryptoErrorCode
  constructor(code: CryptoErrorCode, message?: string) {
    super(message ?? code)
    this.name = 'CryptoError'
    this.code = code
  }
}

export function isCryptoError(err: unknown, code?: CryptoErrorCode): err is CryptoError {
  return err instanceof CryptoError && (code === undefined || err.code === code)
}

/** The text to show for a client-side crypto failure, or `null`. */
export function cryptoErrorMessage(err: unknown): string | null {
  if (!isCryptoError(err)) return null
  return i18n.t(`errors:crypto.${err.code}`)
}
