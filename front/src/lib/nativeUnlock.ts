/**
 * access/unlock-in-installed-app — the installed app's own unlock. Its page is
 * `tauri://localhost`, so the system refuses it the passkeys bound to the
 * server's domain (docs/protected-spaces.md, "Where a space opens").
 *
 * - **YubiKey** (Mac only): the Rust side asks the key over USB, for the very
 *   passkeys the browser uses. This module does what the browser would:
 *   client data, domain check, PRF salts. The server sees no difference.
 * - **Touch ID** (Mac) and **Face ID** (iPhone): a copy of the Secret key
 *   sealed to this device's Secure Enclave, never sent to the server.
 *   Never the YubiKey key.
 */
import { type Bytes, b64url, fromB64url, utf8, concat, wipe } from './crypto/bytes'
import { CryptoError, type CryptoErrorCode } from './crypto/errors'
import { keyIdOf } from './crypto/keys'
import { isInstalledApp, isIosApp } from './crypto/session'
import { serverOrigin } from './serverOrigin'
import { tauriInvoke } from './tauri'
import { type Assertion, PasskeyCancelled } from './webauthn'

/** The installed app on a Mac (an iPad says "Macintosh" too, with touch). */
export function isMacApp(): boolean {
  return isInstalledApp() && /Macintosh/.test(navigator.userAgent) && !(navigator.maxTouchPoints > 1)
}

/** Whether this app can keep a Touch ID or Face ID copy of the Secret key. */
export function keepsOwnCopy(): boolean {
  return isMacApp() || isIosApp()
}

// ------------------------------------------------- the YubiKey prompt

/** What `YubiKeyPrompt` shows: the PIN form, then "touch the key". */
export type YubiKeyStep =
  | { step: 'pin'; touchIdFailed: boolean; submit: (pin: string) => void; cancel: () => void }
  | { step: 'touch' }

let current: YubiKeyStep | null = null
const listeners = new Set<() => void>()

function show(next: YubiKeyStep | null): void {
  current = next
  for (const l of listeners) l()
}

export const yubiKeyPrompt = {
  get: () => current,
  subscribe(listener: () => void): () => void {
    listeners.add(listener)
    return () => listeners.delete(listener)
  },
}

/** Touch ID just failed: the next PIN form says why it is there. */
let touchIdFailed = false

function askPin(): Promise<string> {
  const failed = touchIdFailed
  touchIdFailed = false
  return new Promise((resolve, reject) => {
    show({ step: 'pin', touchIdFailed: failed, submit: resolve, cancel: () => reject(new PasskeyCancelled()) })
  })
}

// ------------------------------------------------------- the YubiKey

const CODES: ReadonlySet<string> = new Set<CryptoErrorCode>([
  'NO_KEY_COPY',
  'YUBIKEY_NOT_FOUND',
  'YUBIKEY_PIN_WRONG',
  'YUBIKEY_PIN_LOCKED',
  'YUBIKEY_NO_PIN',
  'YUBIKEY_NO_ANSWER',
  'TOUCH_ID_UNAVAILABLE',
])

/** The Rust side rejects with `CODE` or `CODE: detail`. */
function nativeError(err: unknown, otherwise: CryptoErrorCode): Error {
  const text = String(err)
  if (text === 'CANCELLED') return new PasskeyCancelled()
  return new CryptoError(CODES.has(text) ? (text as CryptoErrorCode) : otherwise, text)
}

function invoker() {
  const invoke = tauriInvoke()
  if (!invoke) throw new Error('not in the installed app')
  return invoke
}

/**
 * The domain to ask passkeys of: the server's, or a parent of it. The
 * browser's own check, which a USB conversation does not have: a server
 * must not get an answer meant for another site.
 */
export function checkedRpId(asked: string | undefined, origin: string): string {
  const host = new URL(origin).hostname
  const rpId = asked ?? host
  if (rpId === host || (rpId.includes('.') && host.endsWith(`.${rpId}`))) return rpId
  throw new CryptoError('YUBIKEY_FAILED', `the server asked for the passkeys of ${rpId}`)
}

/** WebAuthn PRF: the salt a security key gets is a hash of the page's. */
export async function prfSalt(salt: BufferSource): Promise<Bytes> {
  const bytes = ArrayBuffer.isView(salt) ? new Uint8Array(salt.buffer, salt.byteOffset, salt.byteLength) : new Uint8Array(salt)
  return new Uint8Array(await crypto.subtle.digest('SHA-256', concat(utf8('WebAuthn PRF\0'), bytes)))
}

interface Salts {
  first: BufferSource
  second?: BufferSource
}
interface PrfInputs {
  eval?: Salts
  evalByCredential?: Record<string, Salts>
}
interface NativeAnswer {
  credentialId: string
  authenticatorData: string
  signature: string
  userHandle: string
  outputs: string[]
}

/** One YubiKey gesture at a time: the next waits for its turn. */
let last: Promise<unknown> = Promise.resolve()

/** `getPasskeyDetailed`, answered by the YubiKey plugged into this Mac. */
export function nativeAssertion(
  publicKey: Record<string, unknown>,
  extensions?: AuthenticationExtensionsClientInputs,
): Promise<Assertion> {
  const turn = last.then(() => assertion(publicKey, extensions))
  last = turn.catch(() => {})
  return turn
}

async function assertion(
  publicKey: Record<string, unknown>,
  extensions?: AuthenticationExtensionsClientInputs,
): Promise<Assertion> {
  const invoke = invoker()
  const origin = serverOrigin()
  const rpId = checkedRpId(publicKey.rpId as string | undefined, origin)
  const prf = (extensions as { prf?: PrfInputs } | undefined)?.prf
  const credentials = await Promise.all(
    (publicKey.allowCredentials as { id: string }[]).map(async ({ id }) => {
      const salts = prf?.evalByCredential?.[id] ?? prf?.eval
      const asked = salts ? [salts.first, ...(salts.second ? [salts.second] : [])] : []
      return { id, salts: (await Promise.all(asked.map(prfSalt))).map(b64url) }
    }),
  )
  const clientData = b64url(
    utf8(JSON.stringify({ type: 'webauthn.get', challenge: publicKey.challenge, origin, crossOrigin: false })),
  )
  try {
    const pin = await askPin()
    show({ step: 'touch' })
    const answer = await invoke<NativeAnswer>('security_key_assert', { rpId, clientData, credentials, pin }).catch(
      (err: unknown) => {
        throw nativeError(err, 'YUBIKEY_FAILED')
      },
    )
    const [first, second] = answer.outputs.map(fromB64url)
    return {
      credential: {
        id: answer.credentialId,
        rawId: answer.credentialId,
        type: 'public-key',
        response: {
          authenticatorData: answer.authenticatorData,
          clientDataJSON: clientData,
          signature: answer.signature,
          userHandle: answer.userHandle || null,
        },
      },
      credentialId: answer.credentialId,
      prf: first ?? null,
      prfSecond: second ?? null,
      attachment: 'cross-platform',
    }
  } finally {
    show(null)
  }
}

// ----------------------------------------------- Touch ID and Face ID

/** Whether this device opens the Secret key `keyId` by Touch ID or Face ID. */
export async function touchIdHolds(keyId: string): Promise<boolean> {
  return keepsOwnCopy() && (await invoker()<boolean>('touch_id_has', { keyId }))
}

/** Keep `rawKey` on this device, opened by Touch ID or Face ID. No gesture. */
export async function keepForTouchId(keyId: string, rawKey: Uint8Array): Promise<void> {
  try {
    await invoker()('touch_id_seal', { keyId, key: b64url(rawKey) })
  } catch (err) {
    if (isIosApp()) throw new CryptoError('FACE_ID_UNAVAILABLE', String(err))
    throw nativeError(err, 'TOUCH_ID_UNAVAILABLE')
  }
}

export async function forgetTouchId(keyId: string): Promise<void> {
  await invoker()('touch_id_forget', { keyId })
}

/**
 * The Secret key `keyId` after a fingerprint or a face; `null` when this
 * Mac holds no copy or its copy no longer opens (fingerprints changed, lid
 * closed): the caller then asks for the YubiKey. A cancel throws, and so
 * does an iPhone, which has nothing else to ask for.
 */
export async function openWithTouchId(keyId: string, reason: string): Promise<Bytes | null> {
  const ios = isIosApp()
  if (!(await touchIdHolds(keyId))) {
    if (ios) throw new CryptoError('FACE_ID_NOT_SET_UP')
    return null
  }
  let raw: Bytes
  try {
    raw = fromB64url(await invoker()<string>('touch_id_open', { keyId, reason }))
  } catch (err) {
    const why = nativeError(err, 'TOUCH_ID_UNAVAILABLE')
    if (why instanceof PasskeyCancelled) throw why
    if (ios) throw new CryptoError('FACE_ID_UNAVAILABLE', why.message)
    touchIdFailed = true
    return null
  }
  if ((await keyIdOf(raw)) === keyId) return raw
  wipe(raw)
  if (ios) throw new CryptoError('FACE_ID_UNAVAILABLE', 'the copy holds another key')
  touchIdFailed = true
  return null
}
