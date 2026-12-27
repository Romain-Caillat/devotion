/**
 * access/sign-in-without-password — the bridge between the server's
 * WebAuthn JSON (webauthn-rs: binary fields as unpadded base64url) and
 * the browser's `navigator.credentials`, which speaks ArrayBuffers.
 *
 * The server's challenge is `{ publicKey: {...} }`; the answer sent back
 * is `{ id, rawId, type, response: {...} }` with every binary field
 * base64url-encoded. Client extension results are left out.
 *
 * A registration also says how the authenticator is reached, where
 * `PublicKeyCredential.toJSON()` puts it: `authenticatorAttachment` and
 * `response.transports` (only the values the server knows). The server
 * keeps them, so it can refuse to store the YubiKey key behind Face ID,
 * Touch ID or a phone reached by QR code. They are the browser's report,
 * not a proof.
 *
 * access/enforce-encryption-tiers — every registration asks for the PRF
 * extension (CTAP2 `hmac-secret` on a security key must be switched on
 * when the credential is created), and the `*Detailed` variants hand
 * back what the server never sees: whether PRF is on, and a PRF output.
 * A PRF output is key material: it never goes into the JSON sent back.
 *
 * access/unlock-in-installed-app — in the Mac app the system refuses the
 * server's passkeys: an assertion goes to the YubiKey over USB instead
 * (`nativeUnlock.ts`). The iPhone app has no such way and says so.
 */
import { CryptoError } from './crypto/errors'
import { isIosApp } from './crypto/session'
import { isMacApp, nativeAssertion } from './nativeUnlock'

/** Whether this browser can use passkeys here (secure context + API). */
export function passkeysSupported(): boolean {
  return (
    typeof window !== 'undefined' &&
    window.isSecureContext === true &&
    typeof window.PublicKeyCredential === 'function' &&
    typeof navigator !== 'undefined' &&
    !!navigator.credentials
  )
}

export function base64urlToBuffer(value: string): ArrayBuffer {
  const b64 = value.replace(/-/g, '+').replace(/_/g, '/')
  const padded = b64 + '='.repeat((4 - (b64.length % 4)) % 4)
  const bin = atob(padded)
  const bytes = new Uint8Array(bin.length)
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i)
  return bytes.buffer
}

export function bufferToBase64url(value: ArrayBuffer | ArrayBufferView): string {
  const bytes =
    value instanceof ArrayBuffer
      ? new Uint8Array(value)
      : new Uint8Array(value.buffer, value.byteOffset, value.byteLength)
  let bin = ''
  for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i])
  return btoa(bin).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')
}

/* eslint-disable @typescript-eslint/no-explicit-any */
type Json = Record<string, any>

function descriptors(list: unknown): PublicKeyCredentialDescriptor[] | undefined {
  if (!Array.isArray(list)) return undefined
  return list.map((c: Json) => ({
    type: 'public-key' as const,
    id: base64urlToBuffer(c.id),
    ...(Array.isArray(c.transports) ? { transports: c.transports } : {}),
  }))
}

/** PRF extension results, as the browser reports them. */
interface PrfOutputs {
  enabled?: boolean
  results?: { first?: BufferSource; second?: BufferSource }
}

function prfOutputs(cred: PublicKeyCredential): PrfOutputs | undefined {
  if (typeof cred.getClientExtensionResults !== 'function') return undefined
  return (cred.getClientExtensionResults() as { prf?: PrfOutputs }).prf
}

/** The transports the server knows (`webauthn-rs`). */
const KNOWN_TRANSPORTS = new Set(['usb', 'nfc', 'ble', 'internal', 'hybrid'])

function reportedTransports(response: AuthenticatorAttestationResponse): string[] {
  if (typeof response.getTransports !== 'function') return []
  return response.getTransports().filter((t) => KNOWN_TRANSPORTS.has(t))
}

function toBytes(source: BufferSource): Uint8Array<ArrayBuffer> {
  // `isView`, not `instanceof ArrayBuffer`: a buffer from another realm
  // (an extension's, a test runner's) fails `instanceof`.
  return ArrayBuffer.isView(source)
    ? new Uint8Array(source.buffer.slice(source.byteOffset, source.byteOffset + source.byteLength) as ArrayBuffer)
    : new Uint8Array((source as ArrayBuffer).slice(0))
}

export interface CreatedPasskey {
  /** The JSON the server verifies. */
  credential: Json
  /** `true` / `false` when the browser says whether PRF is on; `null`
   *  when it does not say. Only a first assertion proves it works. */
  prfEnabled: boolean | null
  /** How the authenticator is reached (`internal`, `usb`, `nfc`, `hybrid`…). */
  transports: string[]
}

/** Create a passkey from a server registration challenge, PRF asked. */
export async function createPasskeyDetailed(options: Json): Promise<CreatedPasskey> {
  const pk = options.publicKey as Json
  const publicKey: PublicKeyCredentialCreationOptions = {
    ...(pk as PublicKeyCredentialCreationOptions),
    challenge: base64urlToBuffer(pk.challenge),
    user: { ...pk.user, id: base64urlToBuffer(pk.user.id) },
    excludeCredentials: descriptors(pk.excludeCredentials),
    extensions: { ...(pk.extensions ?? {}), prf: {} } as AuthenticationExtensionsClientInputs,
  }
  const cred = (await navigator.credentials.create({ publicKey })) as PublicKeyCredential | null
  if (!cred) throw new PasskeyCancelled()
  const response = cred.response as AuthenticatorAttestationResponse
  const prf = prfOutputs(cred)
  const transports = reportedTransports(response)
  const attachment = cred.authenticatorAttachment
  return {
    credential: {
      id: cred.id,
      rawId: bufferToBase64url(cred.rawId),
      type: cred.type,
      ...(attachment === 'platform' || attachment === 'cross-platform' ? { authenticatorAttachment: attachment } : {}),
      response: {
        attestationObject: bufferToBase64url(response.attestationObject),
        clientDataJSON: bufferToBase64url(response.clientDataJSON),
        ...(transports.length > 0 ? { transports } : {}),
      },
    },
    prfEnabled: typeof prf?.enabled === 'boolean' ? prf.enabled : null,
    transports,
  }
}

/** Create a passkey from a server registration challenge. */
export async function createPasskey(options: Json): Promise<Json> {
  return (await createPasskeyDetailed(options)).credential
}

export interface Assertion {
  /** The JSON the server verifies: no extension results in it. */
  credential: Json
  /** base64url credential id of the passkey that answered. */
  credentialId: string
  /** The PRF output for the salt asked, or `null` (no PRF on it). */
  prf: Uint8Array<ArrayBuffer> | null
  /** The PRF output for the `second` salt, when one was asked. */
  prfSecond: Uint8Array<ArrayBuffer> | null
  /** `platform` (this device's own passkey) or `cross-platform` (a
   *  security key, or a phone reached by QR code); `null` when unknown. */
  attachment: string | null
}

/**
 * Answer a challenge with a passkey, with extra extension inputs (a PRF
 * evaluation). The challenge may come from the server (a step-up) or be
 * local (an unlock, which the server does not verify).
 */
export async function getPasskeyDetailed(
  options: Json,
  extensions?: AuthenticationExtensionsClientInputs,
): Promise<Assertion> {
  const pk = options.publicKey as Json
  const allow = descriptors(pk.allowCredentials)
  if (isMacApp() && allow && allow.length > 0) return nativeAssertion(pk, extensions)
  if (isIosApp() && allow && allow.length > 0) throw new CryptoError('PASSKEY_NOT_ON_IPHONE')
  const publicKey: PublicKeyCredentialRequestOptions = {
    ...(pk as PublicKeyCredentialRequestOptions),
    challenge: base64urlToBuffer(pk.challenge),
    // An empty list means "any passkey of this site" (discoverable).
    allowCredentials: allow && allow.length > 0 ? allow : undefined,
    ...(extensions ? { extensions: { ...(pk.extensions ?? {}), ...extensions } } : {}),
  }
  const cred = (await navigator.credentials.get({ publicKey })) as PublicKeyCredential | null
  if (!cred) throw new PasskeyCancelled()
  const response = cred.response as AuthenticatorAssertionResponse
  const results = prfOutputs(cred)?.results
  const first = results?.first
  const second = results?.second
  return {
    credential: {
      id: cred.id,
      rawId: bufferToBase64url(cred.rawId),
      type: cred.type,
      response: {
        authenticatorData: bufferToBase64url(response.authenticatorData),
        clientDataJSON: bufferToBase64url(response.clientDataJSON),
        signature: bufferToBase64url(response.signature),
        userHandle: response.userHandle ? bufferToBase64url(response.userHandle) : null,
      },
    },
    credentialId: bufferToBase64url(cred.rawId),
    prf: first ? toBytes(first) : null,
    prfSecond: second ? toBytes(second) : null,
    attachment: cred.authenticatorAttachment ?? null,
  }
}

/** Answer a server sign-in or step-up challenge with a passkey. */
export async function getPasskey(options: Json): Promise<Json> {
  return (await getPasskeyDetailed(options)).credential
}
/* eslint-enable @typescript-eslint/no-explicit-any */

/** The person closed the prompt or the authenticator gave nothing. */
export class PasskeyCancelled extends Error {
  constructor() {
    super('The passkey prompt was closed.')
    this.name = 'PasskeyCancelled'
  }
}

/**
 * True when `err` is the browser's "cancelled / timed out / not allowed"
 * (a `NotAllowedError` DOMException) or our own cancel: nothing to
 * explain beyond "try again".
 */
export function isPasskeyCancel(err: unknown): boolean {
  if (err instanceof PasskeyCancelled) return true
  return (
    typeof err === 'object' &&
    err !== null &&
    (err as { name?: unknown }).name === 'NotAllowedError'
  )
}
