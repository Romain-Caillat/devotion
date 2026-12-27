/**
 * access/enforce-encryption-tiers — giving the level keys to a passkey or
 * to the paper card: first set-up, a backup YubiKey, a new card, and a
 * new device's passkey (recovery).
 *
 * Re-wrapping needs the raw key bytes, which the unlock session never
 * gives back (its keys are non-extractable). So each flow here opens the
 * copies it needs itself (`openWithPasskey`, `openWithCard`), wraps, and
 * wipes the raw bytes in `finally`. Raw keys never reach React state.
 *
 * Gestures are folded where the protocol allows:
 * - opening a copy and answering a server step-up is one gesture (PRF
 *   `evalByCredential` on the step-up's own challenge);
 * - one touch of a YubiKey opens, or receives, both levels (PRF `first`
 *   and `second`, one salt per level).
 *
 * The YubiKey key never exists in a browser page (`canUnlock`): there,
 * set-up and a backup YubiKey cover the Secret level only, and the
 * YubiKey level is set up later in the installed app.
 */
import {
  type KeyCopy,
  type NewKeyCopy,
  type StepUpProof,
  addKeyCopies,
  listKeyCopies,
  passkeyRegistrationOptions,
  registerPasskey,
  stepUpOptions,
} from '../api'
import { isMacApp, keepForTouchId, keepsOwnCopy } from '../nativeUnlock'
import { createPasskeyDetailed } from '../webauthn'
import { type Bytes, b64url, fromB64url, wipe } from './bytes'
import { CryptoError } from './errors'
import {
  type Level,
  LEVELS,
  deriveKek,
  generateLevelKey,
  keyIdOf,
  newSalt,
  unwrapLevelKey,
  wrapLevelKey,
} from './keys'
import { type AuthenticatorKind, type PrfRequest, stepUpWithPrf, unlockAssertion } from './prf'
import { DEFAULT_KDF, type Kdf, recoveryKek } from './recovery'
import { type UnlockSession, unlockSession } from './session'
import { currentCopies, headerOf } from './unlock'

/** A level key opened for the length of one flow. */
export interface OpenKey {
  raw: Bytes
  keyVersion: number
  keyId: string
}
export type OpenKeys = Partial<Record<Level, OpenKey>>

export function wipeKeys(keys: OpenKeys): void {
  for (const level of LEVELS) wipe(keys[level]?.raw)
}

async function freshKey(): Promise<OpenKey> {
  const raw = generateLevelKey()
  return { raw, keyVersion: 1, keyId: await keyIdOf(raw) }
}

/** The passkey copies of `levels`' newest keys, per credential, in level
 *  order: the first is asked with PRF `first`, the second with `second`. */
function passkeySlots(copies: KeyCopy[], levels: Level[]): Map<string, KeyCopy[]> {
  const slots = new Map<string, KeyCopy[]>()
  for (const level of levels) {
    for (const c of currentCopies(copies, level)) {
      if (c.wrapper !== 'passkey' || !c.credentialId) continue
      slots.set(c.credentialId, [...(slots.get(c.credentialId) ?? []), c])
    }
  }
  return slots
}

/**
 * One gesture on a passkey that holds copies of `levels`; the raw keys it
 * opens (a Face ID passkey opens Secret only; a YubiKey may open both).
 * With `challenge`, the same gesture answers that server step-up, and its
 * proof comes back. `NO_KEY_COPY` when no passkey holds any.
 */
export async function openWithPasskey(
  levels: Level[],
  opts: { copies: KeyCopy[]; session?: UnlockSession; challenge?: 'add_passkey' | 'manage_keys' },
): Promise<{ keys: OpenKeys; proof?: StepUpProof }> {
  const session = opts.session ?? unlockSession
  const slots = passkeySlots(opts.copies, levels.filter((l) => session.canUnlock(l)))
  if (slots.size === 0) throw new CryptoError('NO_KEY_COPY')
  const requests: PrfRequest[] = [...slots].map(([credentialId, held]) => ({
    credentialId,
    salt: held[0].salt,
    ...(held[1] ? { second: held[1].salt } : {}),
  }))
  const challenge = opts.challenge
    ? await (opts.challenge === 'add_passkey' ? stepUpOptions('add_passkey') : stepUpOptions('manage_keys'))
    : undefined
  const answer = await unlockAssertion(requests, {
    ...(challenge ? { challenge: { ceremonyId: challenge.ceremonyId, options: challenge.options as Record<string, unknown> } } : {}),
  })
  const keys: OpenKeys = {}
  try {
    const held = slots.get(answer.credentialId) ?? []
    for (const [i, copy] of held.entries()) {
      const output = i === 0 ? answer.output : answer.second
      if (!output) throw new CryptoError('PRF_UNAVAILABLE', 'no PRF output for the second level')
      const kek = await deriveKek(output, fromB64url(copy.salt), copy.level)
      keys[copy.level] = { raw: await unwrapLevelKey(copy, kek, headerOf(copy)), keyVersion: copy.keyVersion, keyId: copy.keyId }
    }
  } catch (err) {
    wipeKeys(keys)
    throw err
  } finally {
    wipe(answer.output)
    wipe(answer.second)
  }
  return { keys, ...(answer.proof ? { proof: answer.proof } : {}) }
}

/** The paper card's words open the Secret key. The checksum is checked
 *  before any slow work: a typo costs no gesture and no wait. */
export async function openWithCard(words: string | string[], copies: KeyCopy[]): Promise<OpenKeys> {
  const copy = currentCopies(copies, 'secret').find((c) => c.wrapper === 'recovery' && c.kdf)
  if (!copy) throw new CryptoError('NO_KEY_COPY')
  const kek = await recoveryKek(words, fromB64url(copy.salt), copy.kdf!)
  return { secret: { raw: await unwrapLevelKey(copy, kek, headerOf(copy)), keyVersion: copy.keyVersion, keyId: copy.keyId } }
}

/**
 * Wrap `keys` for the passkey the person touches now: one gesture proves
 * the step-up and gives one PRF output per level (one salt each). Levels
 * that passkey already holds are skipped; `ALREADY_HAS_COPY` when that
 * leaves nothing. Nothing is sent without a PRF output. `only` restricts
 * the prompt to one credential (the passkey just registered).
 */
export async function wrapForSigner(
  keys: OpenKeys,
  authenticator: AuthenticatorKind,
  opts: { copies: KeyCopy[]; session?: UnlockSession; only?: string },
): Promise<KeyCopy[]> {
  const session = opts.session ?? unlockSession
  const levels = LEVELS.filter((l) => keys[l])
  if (levels.length === 0) throw new CryptoError('NO_KEY_COPY')
  if (keys.yubikey) {
    // K_yubikey never sits in a browser page, and only in a security key.
    if (!session.canUnlock('yubikey')) throw new CryptoError('YUBIKEY_NEEDS_APP')
    if (authenticator !== 'security-key') throw new CryptoError('NOT_A_SECURITY_KEY')
  }
  const salts = levels.map(() => newSalt())
  const challenge = await stepUpOptions('manage_keys')
  const answer = await stepUpWithPrf(challenge.ceremonyId, challenge.options as Record<string, unknown>, salts[0], {
    securityKey: authenticator === 'security-key',
    ...(salts[1] ? { second: salts[1] } : {}),
    ...(opts.only ? { only: opts.only } : {}),
  })
  try {
    if (opts.only && answer.credentialId !== opts.only) throw new CryptoError('WRONG_PASSKEY')
    // The person may touch Face ID instead of the key: this device's own
    // passkey is never a security key. (A phone reached by QR code also
    // reports `cross-platform`: not caught here.)
    if (authenticator === 'security-key' && answer.attachment === 'platform') {
      throw new CryptoError('NOT_A_SECURITY_KEY')
    }
    const copies: NewKeyCopy[] = []
    for (const [i, level] of levels.entries()) {
      const key = keys[level]!
      const holds = opts.copies.some(
        (c) => c.credentialId === answer.credentialId && c.level === level && c.keyVersion === key.keyVersion,
      )
      if (holds) continue
      const output = i === 0 ? answer.output : answer.second!
      const kek = await deriveKek(output, salts[i], level)
      const header = { level, keyVersion: key.keyVersion, keyId: key.keyId }
      copies.push({
        level,
        keyVersion: key.keyVersion,
        keyId: key.keyId,
        wrapper: { kind: 'passkey', authenticator },
        salt: b64url(salts[i]),
        ...(await wrapLevelKey(key.raw, kek, header)),
      })
    }
    if (copies.length === 0) throw new CryptoError('ALREADY_HAS_COPY')
    return await addKeyCopies(copies, answer.proof)
  } finally {
    wipe(answer.output)
    wipe(answer.second)
  }
}

/** Hand the Secret key to the session: the person who just proved it
 *  does not have to unlock again right away. */
async function openSession(keys: OpenKeys, session: UnlockSession): Promise<void> {
  const s = keys.secret
  if (s) await session.unlock('secret', new Uint8Array(s.raw), s.keyVersion)
}

/**
 * First set-up: make the keys and wrap them for the passkey touched now.
 * The Secret key always; the YubiKey key too when that passkey is a
 * YubiKey and this is the installed app. `PRF_UNAVAILABLE` (nothing
 * stored) when that passkey cannot open secrets.
 */
export async function setUpProtection(
  authenticator: AuthenticatorKind,
  session: UnlockSession = unlockSession,
): Promise<KeyCopy[]> {
  const copies = await listKeyCopies()
  if (copies.length > 0) throw new CryptoError('ALREADY_SET_UP')
  const keys: OpenKeys = { secret: await freshKey() }
  try {
    if (authenticator === 'security-key' && session.canUnlock('yubikey')) keys.yubikey = await freshKey()
    const added = await wrapForSigner(keys, authenticator, { copies, session })
    await openSession(keys, session)
    return added
  } finally {
    wipeKeys(keys)
  }
}

/**
 * First protected value of `level`: make its key, wrap it for the passkey
 * touched now (a security key for the YubiKey level) and open the level.
 * Until a spare copy exists, only that passkey opens it.
 */
export async function createLevelKey(level: Level, session: UnlockSession = unlockSession): Promise<void> {
  const keys: OpenKeys = { [level]: await freshKey() }
  try {
    const copies = await listKeyCopies()
    await wrapForSigner(keys, level === 'yubikey' || isMacApp() ? 'security-key' : 'platform', { copies, session })
    const k = keys[level]!
    await session.unlock(level, new Uint8Array(k.raw), k.keyVersion)
  } finally {
    wipeKeys(keys)
  }
}

/**
 * The YubiKey level for a passkey that is a YubiKey, in the installed
 * app: opened from an existing YubiKey copy (a second gesture), or made
 * now when the account has none yet.
 */
async function withYubikeyLevel(keys: OpenKeys, copies: KeyCopy[], session: UnlockSession): Promise<void> {
  if (keys.yubikey || !session.canUnlock('yubikey')) return
  if (currentCopies(copies, 'yubikey').length === 0) {
    keys.yubikey = await freshKey()
    return
  }
  const { keys: more } = await openWithPasskey(['yubikey'], { copies, session })
  keys.yubikey = more.yubikey
}

export type KeySource = { kind: 'passkey' } | { kind: 'card'; words: string | string[] }

/**
 * Give access to a passkey the account already has (a new device's own
 * passkey, a YubiKey registered earlier): open the keys with another
 * passkey or with the paper card, then touch the passkey to give them to.
 * The Secret level is left open in this session. In the installed
 * app, "this device" is a Touch ID or Face ID copy kept on it: the server
 * has none to add.
 */
export async function grantPasskey(
  source: KeySource,
  authenticator: AuthenticatorKind,
  session: UnlockSession = unlockSession,
): Promise<KeyCopy[]> {
  const copies = await listKeyCopies()
  const wantYubikey = authenticator === 'security-key' && session.canUnlock('yubikey')
  const keys =
    source.kind === 'card'
      ? await openWithCard(source.words, copies)
      : (await openWithPasskey(wantYubikey ? ['secret', 'yubikey'] : ['secret'], { copies, session })).keys
  try {
    if (authenticator === 'platform' && keepsOwnCopy()) {
      if (!keys.secret) throw new CryptoError('NO_KEY_COPY')
      await keepForTouchId(keys.secret.keyId, keys.secret.raw)
      await openSession(keys, session)
      return []
    }
    if (wantYubikey) await withYubikeyLevel(keys, copies, session)
    const added = await wrapForSigner(keys, authenticator, { copies, session })
    await openSession(keys, session)
    return added
  } finally {
    wipeKeys(keys)
  }
}

/**
 * Register a (backup) YubiKey as a passkey named `name` and give it the
 * keys. Gestures: an existing passkey (proof to add a passkey, and it
 * opens its copies), the new YubiKey to register it, the new YubiKey
 * again to receive the keys (plus the main YubiKey when the first gesture
 * did not open the YubiKey level). A YubiKey without PRF is not
 * registered: `PRF_UNAVAILABLE`.
 */
export async function addBackupYubiKey(name: string, session: UnlockSession = unlockSession): Promise<KeyCopy[]> {
  const copies = await listKeyCopies()
  const levels: Level[] = session.canUnlock('yubikey') ? ['secret', 'yubikey'] : ['secret']
  const { keys, proof } = await openWithPasskey(levels, { copies, session, challenge: 'add_passkey' })
  try {
    await withYubikeyLevel(keys, copies, session)
    const reg = await passkeyRegistrationOptions(proof)
    const options = reg.options as { publicKey?: Record<string, unknown> }
    const created = await createPasskeyDetailed({
      ...options,
      publicKey: { ...(options.publicKey ?? {}), hints: ['security-key'] },
    })
    if (created.prfEnabled === false) throw new CryptoError('PRF_UNAVAILABLE', 'this YubiKey has no PRF')
    await registerPasskey(reg.ceremonyId, created.credential, name)
    const credentialId = String(created.credential.rawId)
    // The new passkey holds nothing yet: nothing to skip. Past this point
    // it is registered: a failure must say so, or a retry hits "already
    // registered" with no way forward.
    try {
      return await wrapForSigner(keys, 'security-key', { copies, session, only: credentialId })
    } catch (err) {
      const why = err instanceof Error ? err.message : String(err)
      // Refused as not a YubiKey (Face ID answered here, or the server's
      // record says a phone by QR code or a synced passkey): finishing
      // later from "Give a passkey access" meets the same refusal, so
      // the true cause is said instead.
      if ((err as { code?: unknown } | null)?.code === 'NOT_A_SECURITY_KEY') {
        throw new CryptoError('REGISTERED_NOT_A_YUBIKEY', why)
      }
      throw new CryptoError('REGISTERED_WITHOUT_KEYS', why)
    }
  } finally {
    wipeKeys(keys)
  }
}

/**
 * A new paper card for the 24 `words` just shown and confirmed. The slow
 * Argon2id runs first; then one gesture on a passkey that holds the
 * Secret key both opens it and proves the step-up. The server replaces
 * the previous card: its words open nothing any more.
 */
export async function createRecoveryCard(
  words: string[],
  opts: { kdf?: Kdf; session?: UnlockSession } = {},
): Promise<KeyCopy[]> {
  const kdf = opts.kdf ?? DEFAULT_KDF
  const salt = newSalt()
  const kek = await recoveryKek(words, salt, kdf)
  const copies = await listKeyCopies()
  const { keys, proof } = await openWithPasskey(['secret'], { copies, session: opts.session, challenge: 'manage_keys' })
  try {
    const key = keys.secret
    if (!key || !proof) throw new CryptoError('NO_KEY_COPY')
    const header = { level: 'secret' as const, keyVersion: key.keyVersion, keyId: key.keyId }
    return await addKeyCopies(
      [
        {
          level: 'secret',
          keyVersion: key.keyVersion,
          keyId: key.keyId,
          wrapper: { kind: 'recovery', kdf },
          salt: b64url(salt),
          ...(await wrapLevelKey(key.raw, kek, header)),
        },
      ],
      proof,
    )
  } finally {
    wipeKeys(keys)
  }
}
