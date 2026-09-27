/**
 * access/enforce-encryption-tiers — the WebAuthn PRF extension, on top
 * of `lib/webauthn.ts`.
 *
 * A passkey with PRF (Apple and Google passkeys, a YubiKey through CTAP2
 * `hmac-secret`) turns a salt into 32 secret bytes, the same every time,
 * and only after its own user verification (Face ID, Touch ID, PIN).
 * That output, through HKDF (`keys.deriveKek`), opens the passkey's
 * wrapped copy of a level key. It never leaves the page.
 *
 * - `unlockAssertion` asks with a **local** challenge: the server does
 *   not need to see an unlock, it only served the wrapped copies.
 * - `stepUpWithPrf` answers a server step-up and gets the PRF output in
 *   the same gesture (adding a copy: the proof goes to the server, the
 *   output stays here).
 *
 * A passkey that answers without a PRF output cannot open secrets:
 * `PRF_UNAVAILABLE`, for the interface to say so plainly.
 */
import { getPasskeyDetailed } from '../webauthn'
import { type Bytes, b64url, fromB64url, randomBytes } from './bytes'
import { CryptoError } from './errors'

export type AuthenticatorKind = 'platform' | 'security-key'

/**
 * How a passkey is reached, from its registration transports: a key
 * plugged in or tapped (USB, NFC, Bluetooth) without `internal` or
 * `hybrid` is a security key. A phone used by QR code reports `hybrid`
 * and is not one (NON MESURÉ against real authenticators).
 */
export function authenticatorOf(transports: readonly string[]): AuthenticatorKind {
  const external = transports.some((t) => t === 'usb' || t === 'nfc' || t === 'ble')
  const platformish = transports.some((t) => t === 'internal' || t === 'hybrid')
  return external && !platformish ? 'security-key' : 'platform'
}

export interface PrfRequest {
  /** base64url credential id. */
  credentialId: string
  /** base64url salt of that credential's copy. */
  salt: string
}

export interface PrfAnswer {
  credentialId: string
  output: Bytes
}

/**
 * One gesture on any of `requests`' passkeys; the PRF output for the
 * salt of the one that answered. `rpId` defaults to this page's host,
 * which is the server's default relying party.
 */
export async function unlockAssertion(requests: PrfRequest[], rpId?: string): Promise<PrfAnswer> {
  if (requests.length === 0) throw new CryptoError('NO_KEY_COPY', 'no passkey copy to ask')
  const evalByCredential: Record<string, { first: Bytes }> = {}
  for (const r of requests) evalByCredential[r.credentialId] = { first: fromB64url(r.salt) }
  const answer = await getPasskeyDetailed(
    {
      publicKey: {
        challenge: b64url(randomBytes(32)),
        allowCredentials: requests.map((r) => ({ type: 'public-key', id: r.credentialId })),
        userVerification: 'required',
        timeout: 120_000,
        ...(rpId ? { rpId } : {}),
      },
    },
    { prf: { evalByCredential } } as AuthenticationExtensionsClientInputs,
  )
  if (!answer.prf) throw new CryptoError('PRF_UNAVAILABLE', 'this passkey gave no PRF output')
  return { credentialId: answer.credentialId, output: answer.prf }
}

/**
 * Answer a server step-up (`options` from `POST /api/passkeys/step-up`)
 * and evaluate the PRF on `salt` in the same gesture. `proof` is what the
 * server verifies; `output` stays on this device.
 */
export async function stepUpWithPrf(
  ceremonyId: string,
  options: Record<string, unknown>,
  salt: Uint8Array,
  opts: { securityKey?: boolean } = {},
): Promise<{
  proof: { ceremonyId: string; credential: Record<string, unknown> }
  credentialId: string
  output: Bytes
  attachment: string | null
}> {
  // `hints` steers the browser's prompt to a plugged-in or tapped key.
  const pk = (options.publicKey ?? {}) as Record<string, unknown>
  const asked = opts.securityKey ? { ...options, publicKey: { ...pk, hints: ['security-key'] } } : options
  const answer = await getPasskeyDetailed(asked, {
    prf: { eval: { first: new Uint8Array(salt) } },
  } as AuthenticationExtensionsClientInputs)
  if (!answer.prf) throw new CryptoError('PRF_UNAVAILABLE', 'this passkey gave no PRF output')
  return {
    proof: { ceremonyId, credential: answer.credential },
    credentialId: answer.credentialId,
    output: answer.prf,
    attachment: answer.attachment,
  }
}
