/**
 * access/enforce-encryption-tiers — set-up, the card, a backup YubiKey
 * and a new device, end to end on the real Web Crypto: only the
 * authenticators and the server are faked. A fake passkey's PRF output
 * is HMAC-SHA256(its secret, salt), so a copy opens only with the
 * passkey it was made for.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { KeyCopy, NewKeyCopy, StepUpProof } from '../api'
import { b64url, fromB64url } from './bytes'
import { isCryptoError } from './errors'
import { UnlockSession } from './session'
import { generateRecoveryWords, type Kdf, wordsAreValid } from './recovery'

const server = vi.hoisted(() => ({ copies: [] as KeyCopy[], passkeys: [] as string[], seq: 0 }))
const apiMock = vi.hoisted(() => ({
  listKeyCopies: vi.fn(async () => structuredClone(server.copies)),
  stepUpOptions: vi.fn(async () => ({
    ceremonyId: `c${++server.seq}`,
    options: { publicKey: { challenge: 'AAE', allowCredentials: server.passkeys.map((id) => ({ type: 'public-key', id })) } },
  })),
  addKeyCopies: vi.fn(async (copies: NewKeyCopy[], proof: StepUpProof) => {
    const signer = (proof.credential as { id: string }).id
    if (copies.some((c) => c.wrapper.kind === 'recovery')) server.copies = server.copies.filter((c) => c.wrapper !== 'recovery')
    const added = copies.map((c) => ({
      id: `k${++server.seq}`,
      level: c.level,
      keyVersion: c.keyVersion,
      keyId: c.keyId,
      wrapper: c.wrapper.kind,
      ...(c.wrapper.kind === 'passkey'
        ? { credentialId: signer, authenticator: c.wrapper.authenticator }
        : { kdf: c.wrapper.kdf }),
      alg: c.alg,
      salt: c.salt,
      iv: c.iv,
      ct: c.ct,
      createdAt: '',
    })) as KeyCopy[]
    server.copies.push(...added)
    return added
  }),
  passkeyRegistrationOptions: vi.fn(async () => ({ ceremonyId: 'reg', options: { publicKey: { challenge: 'AAE', user: { id: 'AQ', name: 'me', displayName: 'Me' } } } })),
  registerPasskey: vi.fn(async () => ({})),
}))
vi.mock('../api', () => apiMock)

import { addBackupYubiKey, createRecoveryCard, grantPasskey, setUpProtection } from './enrol'
import { unlockWithPasskey } from './unlock'

// ------------------------------------------------------------ fakes

interface FakeKey {
  secret: Uint8Array
  attachment: 'platform' | 'cross-platform'
  prf: boolean
}
const keys = new Map<string, FakeKey>()
let touch = ''
/** Which passkey the person touches at each gesture, in order. */
let touches: string[] = []

function fakeKey(byte: number, attachment: FakeKey['attachment'] = 'platform', prf = true): string {
  const id = b64url(new Uint8Array([byte, byte]))
  keys.set(id, { secret: new Uint8Array(32).fill(byte), attachment, prf })
  server.passkeys.push(id)
  return id
}

async function prfOf(secret: Uint8Array, salt: BufferSource): Promise<ArrayBuffer> {
  const k = await crypto.subtle.importKey('raw', new Uint8Array(secret), { name: 'HMAC', hash: 'SHA-256' }, false, ['sign'])
  return crypto.subtle.sign('HMAC', k, salt)
}

type EvalIn = { first: BufferSource; second?: BufferSource }
const get = vi.fn(async ({ publicKey }: { publicKey: PublicKeyCredentialRequestOptions }) => {
  touch = touches.shift() ?? touch
  const key = keys.get(touch)!
  const allowed = publicKey.allowCredentials?.map((c) => b64url(new Uint8Array(c.id as ArrayBuffer)))
  if (allowed && !allowed.includes(touch)) throw new DOMException('not allowed', 'NotAllowedError')
  const prfIn = (publicKey.extensions as { prf?: { eval?: EvalIn; evalByCredential?: Record<string, EvalIn> } }).prf
  const salts = prfIn?.eval ?? prfIn?.evalByCredential?.[touch]
  // Like hmac-secret: another secret when user verification is not required.
  const secret = publicKey.userVerification === 'required' ? key.secret : key.secret.map((b) => b ^ 0xff)
  const results =
    key.prf && salts
      ? {
          first: await prfOf(secret, salts.first),
          ...(salts.second ? { second: await prfOf(secret, salts.second) } : {}),
        }
      : undefined
  return {
    id: touch,
    rawId: fromB64url(touch).buffer,
    type: 'public-key',
    authenticatorAttachment: key.attachment,
    response: {
      authenticatorData: new Uint8Array([1]).buffer,
      clientDataJSON: new Uint8Array([2]).buffer,
      signature: new Uint8Array([3]).buffer,
      userHandle: null,
    },
    getClientExtensionResults: () => (results ? { prf: { results } } : {}),
  }
})
let created: { id: string; prf: boolean } | null = null
const create = vi.fn(async () => {
  const id = created!.id
  return {
    id,
    rawId: fromB64url(id).buffer,
    type: 'public-key',
    response: {
      attestationObject: new Uint8Array([1]).buffer,
      clientDataJSON: new Uint8Array([2]).buffer,
      getTransports: () => ['usb'],
    },
    getClientExtensionResults: () => ({ prf: { enabled: created!.prf } }),
  }
})

const LIGHT: Kdf = { alg: 'argon2id', m: 8, t: 1, p: 1 }
const browser = () => new UnlockSession({ installedApp: () => false })
const app = () => new UnlockSession({ installedApp: () => true })

async function codeOf(p: Promise<unknown>) {
  const err = await p.then(() => null, (e: unknown) => e)
  return isCryptoError(err) ? err.code : err
}

beforeEach(() => {
  server.copies = []
  server.passkeys = []
  keys.clear()
  touches = []
  vi.stubGlobal('navigator', { ...navigator, credentials: { get, create } })
})
afterEach(() => {
  vi.unstubAllGlobals()
  vi.clearAllMocks()
})

// ------------------------------------------------------------ tests

describe('first set-up', () => {
  it('wraps the Secret key for the passkey touched, which reopens it later', async () => {
    const faceId = fakeKey(1)
    touches = [faceId]
    const session = browser()
    await setUpProtection('platform', session)
    expect(server.copies.map((c) => [c.level, c.credentialId])).toEqual([['secret', faceId]])
    expect(session.isUnlocked('secret')).toBe(true)

    session.lockAll()
    touches = [faceId]
    await unlockWithPasskey('secret', session)
    expect(session.isUnlocked('secret')).toBe(true)
  })

  it('a passkey without PRF stores nothing', async () => {
    touches = [fakeKey(1, 'platform', false)]
    expect(await codeOf(setUpProtection('platform', browser()))).toBe('PRF_UNAVAILABLE')
    expect(apiMock.addKeyCopies).not.toHaveBeenCalled()
  })

  it('in the app, one touch of a YubiKey receives both keys, each under its own salt', async () => {
    const yubikey = fakeKey(3, 'cross-platform')
    touches = [yubikey]
    await setUpProtection('security-key', app())
    expect(server.copies.map((c) => c.level).sort()).toEqual(['secret', 'yubikey'])
    expect(server.copies[0].salt).not.toBe(server.copies[1].salt)
    expect(get).toHaveBeenCalledTimes(1)
  })

  it('Face ID touched when a YubiKey was asked stores nothing', async () => {
    touches = [fakeKey(1, 'platform')]
    expect(await codeOf(setUpProtection('security-key', app()))).toBe('NOT_A_SECURITY_KEY')
    expect(apiMock.addKeyCopies).not.toHaveBeenCalled()
  })
})

describe('recovery card and a new device', () => {
  it('a device that lost every passkey gets back in with the card, then its new passkey opens the fields', async () => {
    const oldPhone = fakeKey(1)
    touches = [oldPhone]
    await setUpProtection('platform', browser())
    const words = generateRecoveryWords()
    touches = [oldPhone]
    await createRecoveryCard(words, { kdf: LIGHT, session: browser() })
    expect(server.copies.filter((c) => c.wrapper === 'recovery')).toHaveLength(1)

    // The new device's passkey holds nothing yet: the browser offers
    // only the old phone's, which is gone.
    const newLaptop = fakeKey(2)
    const session = browser()
    touches = [newLaptop]
    expect(await codeOf(unlockWithPasskey('secret', session))).toMatchObject({ name: 'NotAllowedError' })

    touches = [newLaptop]
    await grantPasskey({ kind: 'card', words }, 'platform', session)
    session.lockAll()
    touches = [newLaptop]
    await unlockWithPasskey('secret', session)
    expect(session.isUnlocked('secret')).toBe(true)
  })

  it('a typo in the words costs no gesture', async () => {
    const phone = fakeKey(1)
    touches = [phone]
    await setUpProtection('platform', browser())
    const words = generateRecoveryWords()
    touches = [phone]
    await createRecoveryCard(words, { kdf: LIGHT, session: browser() })
    get.mockClear()
    // A changed word the checksum catches (a few in 256 slip through).
    const typo = [...words]
    for (const w of ['abandon', 'ability', 'zoo', 'zone', 'zero']) {
      if (w === words[5]) continue
      typo[5] = w
      if (!wordsAreValid(typo)) break
    }
    expect(await codeOf(grantPasskey({ kind: 'card', words: typo }, 'platform', browser()))).toBe('INVALID_RECOVERY_WORDS')
    expect(get).not.toHaveBeenCalled()
  })

  it('giving access to a passkey that already has it sends nothing', async () => {
    const phone = fakeKey(1)
    touches = [phone]
    await setUpProtection('platform', browser())
    apiMock.addKeyCopies.mockClear()
    touches = [phone, phone]
    expect(await codeOf(grantPasskey({ kind: 'passkey' }, 'platform', browser()))).toBe('ALREADY_HAS_COPY')
    expect(apiMock.addKeyCopies).not.toHaveBeenCalled()
  })
})

describe('backup YubiKey', () => {
  it('in the app, gets both keys from the main YubiKey: one proof, one registration, one touch', async () => {
    const main = fakeKey(3, 'cross-platform')
    touches = [main]
    await setUpProtection('security-key', app())
    const backup = b64url(new Uint8Array([4, 4]))
    keys.set(backup, { secret: new Uint8Array(32).fill(4), attachment: 'cross-platform', prf: true })
    created = { id: backup, prf: true }
    apiMock.registerPasskey.mockImplementationOnce(async () => {
      server.passkeys.push(backup)
      return {}
    })
    get.mockClear()
    touches = [main, backup]
    await addBackupYubiKey('Backup', app())
    expect(get).toHaveBeenCalledTimes(2)
    const backupLevels = server.copies.filter((c) => c.credentialId === backup).map((c) => c.level).sort()
    expect(backupLevels).toEqual(['secret', 'yubikey'])

    // The backup alone opens both levels.
    const session = app()
    touches = [backup]
    await unlockWithPasskey('yubikey', session)
    expect(session.isUnlocked('yubikey')).toBe(true)
  })

  it('a phone touched instead of the backup YubiKey is said to be no YubiKey', async () => {
    const main = fakeKey(3, 'cross-platform')
    touches = [main]
    await setUpProtection('security-key', app())
    // A phone reached by QR code answers as `cross-platform`: only the
    // server's record of its registration tells it from a YubiKey.
    const phone = b64url(new Uint8Array([6, 6]))
    keys.set(phone, { secret: new Uint8Array(32).fill(6), attachment: 'cross-platform', prf: true })
    created = { id: phone, prf: true }
    apiMock.registerPasskey.mockImplementationOnce(async () => {
      server.passkeys.push(phone)
      return {}
    })
    apiMock.addKeyCopies.mockImplementationOnce(async () => {
      throw Object.assign(new Error('Insufficient role.'), { code: 'NOT_A_SECURITY_KEY' })
    })
    touches = [main, phone]
    expect(await codeOf(addBackupYubiKey('Backup', app()))).toBe('REGISTERED_NOT_A_YUBIKEY')
    expect(server.copies.filter((c) => c.credentialId === phone)).toEqual([])
  })

  it('a YubiKey without PRF is not registered', async () => {
    const phone = fakeKey(1)
    touches = [phone]
    await setUpProtection('platform', browser())
    created = { id: b64url(new Uint8Array([5, 5])), prf: false }
    touches = [phone]
    expect(await codeOf(addBackupYubiKey('Backup', browser()))).toBe('PRF_UNAVAILABLE')
    expect(apiMock.registerPasskey).not.toHaveBeenCalled()
  })
})

describe('Touch ID on the Mac app, Face ID on the iPhone app (access/unlock-in-installed-app)', () => {
  it.each([
    ['Macintosh', 0],
    ['iPhone', 5],
  ])('%s: is given the Secret key by the card, opens it alone, and tells the server nothing', async (userAgent, maxTouchPoints) => {
    const kept = new Map<string, string>()
    const invoke = vi.fn(async (cmd: string, args: { keyId: string; key: string }) => {
      if (cmd === 'touch_id_has') return kept.has(args.keyId)
      if (cmd === 'touch_id_seal') return void kept.set(args.keyId, args.key)
      if (cmd === 'touch_id_open') return kept.get(args.keyId)
      throw new Error(cmd)
    })
    touch = fakeKey(1)
    await setUpProtection('platform', new UnlockSession())
    const words = generateRecoveryWords()
    await createRecoveryCard(words, { kdf: LIGHT, session: new UnlockSession() })
    const before = structuredClone(server.copies)

    vi.stubGlobal('__TAURI_INTERNALS__', { invoke })
    vi.stubGlobal('navigator', { userAgent, maxTouchPoints, credentials: undefined })
    await grantPasskey({ kind: 'card', words }, 'platform', new UnlockSession())
    expect(server.copies).toEqual(before)

    const session = new UnlockSession()
    await unlockWithPasskey('secret', session)
    expect(session.isUnlocked('secret')).toBe(true)
    expect(session.isUnlocked('yubikey')).toBe(false)
  })
})
