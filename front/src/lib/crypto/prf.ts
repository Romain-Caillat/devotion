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
 * One gesture evaluates up to two salts (`first`, `second`): one per
 * level, so a YubiKey opens, or is given, both keys in one touch while
 * each level keeps its own salt.
 *
 * - `unlockAssertion` asks with a **local** challenge: the server does
 *   not need to see an unlock, it only served the wrapped copies. Given a
 *   server challenge instead, the same gesture is also a step-up proof.
 * - `stepUpWithPrf` answers a server step-up and gets the PRF output for
 *   fresh salts in the same gesture (adding a copy: the proof goes to the
 *   server, the output stays here).
 *
 * A passkey that answers without a PRF output cannot open secrets:
 * `PRF_UNAVAILABLE`, for the interface to say so plainly.
 */
import type { StepUpProof } from '../api'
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
  /** base64url salt of that credential's first copy. */
  salt: string
  /** base64url salt of its second copy (the other level), if any. */
  second?: string
}

export interface PrfAnswer {
  credentialId: string
  output: Bytes
  /** The output for the request's `second` salt, `null` when not asked
   *  or not given. */
  second: Bytes | null
  /** The step-up proof, when a server challenge was answered. */
  proof?: StepUpProof
}

/**
 * One gesture on any of `requests`' passkeys; the PRF outputs for the
 * salts of the one that answered. With `challenge` (from
 * `POST /api/passkeys/step-up`), the gesture is also that step-up's proof;
 * without, the challenge is local. `rpId` defaults to this page's host,
 * which is the server's default relying party.
 */
export async function unlockAssertion(
  requests: PrfRequest[],
  opts: { challenge?: { ceremonyId: string; options: Record<string, unknown> }; rpId?: string } = {},
): Promise<PrfAnswer> {
  if (requests.length === 0) throw new CryptoError('NO_KEY_COPY', 'no passkey copy to ask')
  const evalByCredential: Record<string, { first: Bytes; second?: Bytes }> = {}
  for (const r of requests) {
    evalByCredential[r.credentialId] = { first: fromB64url(r.salt), ...(r.second ? { second: fromB64url(r.second) } : {}) }
  }
  const options = opts.challenge
    ? {
        ...opts.challenge.options,
        // Same PRF output as the local unlock: always with user verification.
        publicKey: { ...((opts.challenge.options.publicKey ?? {}) as Record<string, unknown>), userVerification: 'required' },
      }
    : {
        publicKey: {
          challenge: b64url(randomBytes(32)),
          allowCredentials: requests.map((r) => ({ type: 'public-key', id: r.credentialId })),
          userVerification: 'required',
          timeout: 120_000,
          ...(opts.rpId ? { rpId: opts.rpId } : {}),
        },
      }
  const answer = await getPasskeyDetailed(options, { prf: { evalByCredential } } as AuthenticationExtensionsClientInputs)
  // A passkey with no copy answered a server challenge: it has nothing
  // to open, whatever its PRF.
  if (!(answer.credentialId in evalByCredential)) throw new CryptoError('NO_KEY_COPY', 'this passkey holds no copy')
  if (!answer.prf) throw new CryptoError('PRF_UNAVAILABLE', 'this passkey gave no PRF output')
  return {
    credentialId: answer.credentialId,
    output: answer.prf,
    second: answer.prfSecond,
    ...(opts.challenge ? { proof: { ceremonyId: opts.challenge.ceremonyId, credential: answer.credential } as StepUpProof } : {}),
  }
}

/**
 * Answer a server step-up (`options` from `POST /api/passkeys/step-up`)
 * and evaluate the PRF on `salt` (and `second`) in the same gesture.
 * `proof` is what the server verifies; the outputs stay on this device.
 * `only` narrows the prompt to one credential (the passkey just
 * registered), so the person cannot touch another one by mistake.
 */
export async function stepUpWithPrf(
  ceremonyId: string,
  options: Record<string, unknown>,
  salt: Uint8Array,
  opts: { securityKey?: boolean; second?: Uint8Array; only?: string } = {},
): Promise<{
  proof: StepUpProof
  credentialId: string
  output: Bytes
  second: Bytes | null
  attachment: string | null
}> {
  // A YubiKey's hmac-secret gives another output without user
  // verification: a copy wrapped without it would never open under the
  // unlock, which requires it.
  const pk: Record<string, unknown> = { ...((options.publicKey ?? {}) as Record<string, unknown>), userVerification: 'required' }
  // `hints` steers the browser's prompt to a plugged-in or tapped key.
  if (opts.securityKey) pk.hints = ['security-key']
  if (opts.only && Array.isArray(pk.allowCredentials)) {
    pk.allowCredentials = (pk.allowCredentials as { id: string }[]).filter((c) => c.id === opts.only)
  }
  const answer = await getPasskeyDetailed({ ...options, publicKey: pk }, {
    prf: { eval: { first: new Uint8Array(salt), ...(opts.second ? { second: new Uint8Array(opts.second) } : {}) } },
  } as AuthenticationExtensionsClientInputs)
  if (!answer.prf || (opts.second && !answer.prfSecond)) {
    throw new CryptoError('PRF_UNAVAILABLE', 'this passkey gave no PRF output')
  }
  return {
    proof: { ceremonyId, credential: answer.credential } as StepUpProof,
    credentialId: answer.credentialId,
    output: answer.prf,
    second: answer.prfSecond,
    attachment: answer.attachment,
  }
}
