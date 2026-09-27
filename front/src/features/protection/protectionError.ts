import { cryptoErrorMessage } from '@/lib/crypto/errors'
import { passkeyErrorMessage } from '@/lib/passkeyErrors'

/** The text for a failed protection step: a client-side crypto refusal
 *  (no PRF, wrong card, not a YubiKey) by its code, else the passkey or
 *  server reason, else `fallback`. */
export function protectionError(err: unknown, fallback: string): string {
  return cryptoErrorMessage(err) ?? passkeyErrorMessage(err, fallback)
}
