/**
 * access/enforce-encryption-tiers — the unlock session, the PRF paths
 * (present and absent), unlocking from the server's wrapped copies, and
 * the clipboard that forgets.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { b64url } from './bytes'
import { isCryptoError } from './errors'
import { deriveKek, keyIdOf, wrapLevelKey } from './keys'
import { SECRET_TTL_MS, UnlockSession, YUBIKEY_TTL_MS, installAutoLock } from './session'
import { copySecret } from './clipboard'

const apiMock = vi.hoisted(() => ({
  listKeyCopies: vi.fn(),
  stepUpOptions: vi.fn(),
  addKeyCopy: vi.fn(),
}))
vi.mock('../api', () => apiMock)

import { addPasskeyCopy, unlockWithPasskey } from './unlock'
import { stepUpWithPrf, unlockAssertion } from './prf'

const filled = (n: number, v: number) => new Uint8Array(n).fill(v)

function clockSession(installedApp = false) {
  let t = 1_000_000
  const session = new UnlockSession({ now: () => t, installedApp: () => installedApp })
  return { session, advance: (ms: number) => (t += ms) }
}

async function codeOf(p: Promise<unknown>) {
  const err = await p.then(() => null, (e: unknown) => e)
  return isCryptoError(err) ? err.code : err
}

describe('unlock session', () => {
  it('Secret stays open 15 minutes from the unlock, using it does not extend it', async () => {
    const { session, advance } = clockSession()
    await session.unlock('secret', filled(32, 1), 1)
    advance(SECRET_TTL_MS - 1000)
    expect(session.get('secret')).not.toBeNull()
    advance(1000)
    expect(session.get('secret')).toBeNull()
    expect(await codeOf(Promise.resolve().then(() => session.require('secret')))).toBe('LOCKED')
  })

  it('YubiKey stays open a few minutes after each use', async () => {
    const { session, advance } = clockSession(true)
    await session.unlock('yubikey', filled(32, 2), 1)
    advance(YUBIKEY_TTL_MS - 1000)
    expect(session.get('yubikey')).not.toBeNull()
    advance(YUBIKEY_TTL_MS - 1000)
    expect(session.get('yubikey')).not.toBeNull()
    advance(YUBIKEY_TTL_MS)
    expect(session.get('yubikey')).toBeNull()
  })

  it('the auto-lock clock does not keep a YubiKey key alive', async () => {
    vi.useFakeTimers()
    try {
      const session = new UnlockSession({ installedApp: () => true })
      const uninstall = installAutoLock(session)
      await session.unlock('yubikey', filled(32, 2), 1)
      vi.advanceTimersByTime(YUBIKEY_TTL_MS + 1000)
      expect(session.isUnlocked('yubikey')).toBe(false)
      uninstall()
    } finally {
      vi.useRealTimers()
    }
  })

  it('YubiKey fields never open in the browser', async () => {
    const { session } = clockSession(false)
    expect(await codeOf(session.unlock('yubikey', filled(32, 2), 1))).toBe('YUBIKEY_NEEDS_APP')
    expect(session.isUnlocked('yubikey')).toBe(false)
  })

  it('the raw key is wiped once held', async () => {
    const { session } = clockSession()
    const raw = filled(32, 7)
    await session.unlock('secret', raw, 1)
    expect(raw.every((b) => b === 0)).toBe(true)
  })

  it('everything locks when the page is hidden', async () => {
    const { session } = clockSession()
    await session.unlock('secret', filled(32, 1), 1)
    const uninstall = installAutoLock(session, document)
    Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => 'hidden' })
    document.dispatchEvent(new Event('visibilitychange'))
    expect(session.isUnlocked('secret')).toBe(false)
    uninstall()
    Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => 'visible' })
  })
})

// ------------------------------------------------------------ PRF

type Ext = { prf?: { results?: { first?: ArrayBuffer } } }

function stubGet(ext: Ext, rawId = new Uint8Array([9, 9]).buffer, authenticatorAttachment = 'cross-platform') {
  const get = vi.fn().mockResolvedValue({
    id: 'CQk',
    rawId,
    type: 'public-key',
    authenticatorAttachment,
    response: {
      authenticatorData: new Uint8Array([1]).buffer,
      clientDataJSON: new Uint8Array([2]).buffer,
      signature: new Uint8Array([3]).buffer,
      userHandle: null,
    },
    getClientExtensionResults: () => ext,
  })
  vi.stubGlobal('navigator', { ...navigator, credentials: { get } })
  return get
}

afterEach(() => {
  vi.unstubAllGlobals()
  vi.useRealTimers()
  apiMock.listKeyCopies.mockReset()
  apiMock.stepUpOptions.mockReset()
  apiMock.addKeyCopy.mockReset()
})

describe('PRF', () => {
  it('a passkey without PRF is reported, not treated as a wrong key', async () => {
    stubGet({})
    expect(await codeOf(unlockAssertion([{ credentialId: 'CQk', salt: b64url(filled(32, 3)) }]))).toBe('PRF_UNAVAILABLE')
  })

  it('asks every copy its own salt, and returns the answering one', async () => {
    const get = stubGet({ prf: { results: { first: filled(32, 4).buffer } } })
    const out = await unlockAssertion([
      { credentialId: 'AQ', salt: b64url(filled(32, 1)) },
      { credentialId: 'CQk', salt: b64url(filled(32, 2)) },
    ])
    expect(out.credentialId).toBe('CQk')
    expect(Array.from(out.output)).toEqual(Array.from(filled(32, 4)))
    const pk = get.mock.calls[0][0].publicKey
    expect(Object.keys(pk.extensions.prf.evalByCredential)).toEqual(['AQ', 'CQk'])
    expect(pk.userVerification).toBe('required')
  })

  it('the step-up proof sent to the server carries no PRF output', async () => {
    stubGet({ prf: { results: { first: filled(32, 0xab).buffer } } })
    const { proof, output } = await stepUpWithPrf('c1', { publicKey: { challenge: 'AAE', allowCredentials: [] } }, filled(32, 1))
    expect(output[0]).toBe(0xab)
    expect(JSON.stringify(proof)).not.toContain(b64url(filled(32, 0xab)))
    expect(JSON.stringify(proof)).not.toContain('prf')
  })
})

describe('unlocking from the server copies', () => {
  const prf = filled(32, 0x42)
  const salt = filled(32, 0x24)
  const raw = filled(32, 0x2a)

  beforeEach(async () => {
    const keyId = await keyIdOf(raw)
    const wrapped = await wrapLevelKey(raw, await deriveKek(prf, salt, 'secret'), { level: 'secret', keyVersion: 1, keyId })
    apiMock.listKeyCopies.mockResolvedValue([
      { id: 'k1', level: 'secret', keyVersion: 1, keyId, wrapper: 'passkey', credentialId: 'CQk', salt: b64url(salt), ...wrapped, createdAt: '' },
    ])
  })

  it('one gesture opens the Secret level', async () => {
    stubGet({ prf: { results: { first: new Uint8Array(prf).buffer } } })
    const { session } = clockSession()
    await unlockWithPasskey('secret', session)
    expect(session.isUnlocked('secret')).toBe(true)
  })

  it('another passkey output does not open it', async () => {
    stubGet({ prf: { results: { first: filled(32, 1).buffer } } })
    const { session } = clockSession()
    expect(await codeOf(unlockWithPasskey('secret', session))).toBe('WRONG_KEY')
    expect(session.isUnlocked('secret')).toBe(false)
  })

  it('without a copy for this level there is nothing to ask', async () => {
    const { session } = clockSession(true)
    expect(await codeOf(unlockWithPasskey('yubikey', session))).toBe('NO_KEY_COPY')
  })

  it('the YubiKey key is not wrapped for this device\'s own passkey, nor in a browser', async () => {
    apiMock.stepUpOptions.mockResolvedValue({ ceremonyId: 'c1', options: { publicKey: { challenge: 'AAE' } } })
    const get = stubGet({ prf: { results: { first: filled(32, 1).buffer } } }, undefined, 'platform')
    const app = clockSession(true).session
    expect(await codeOf(addPasskeyCopy('yubikey', raw, 1, 'security-key', app))).toBe('NOT_A_SECURITY_KEY')
    expect(get.mock.calls[0][0].publicKey.hints).toEqual(['security-key'])
    const browser = clockSession(false).session
    expect(await codeOf(addPasskeyCopy('yubikey', raw, 1, 'security-key', browser))).toBe('YUBIKEY_NEEDS_APP')
    expect(apiMock.addKeyCopy).not.toHaveBeenCalled()
  })

  it('adding a copy from a passkey without PRF sends nothing', async () => {
    apiMock.stepUpOptions.mockResolvedValue({ ceremonyId: 'c1', options: { publicKey: { challenge: 'AAE' } } })
    stubGet({})
    expect(await codeOf(addPasskeyCopy('secret', raw, 1, 'platform'))).toBe('PRF_UNAVAILABLE')
    expect(apiMock.addKeyCopy).not.toHaveBeenCalled()
  })
})

describe('copy without showing', () => {
  it('clears the clipboard after 60 seconds, unless something else was copied', async () => {
    vi.useFakeTimers()
    let content = ''
    const clipboard = { writeText: vi.fn(async (t: string) => void (content = t)), readText: vi.fn(async () => content) }
    await copySecret('FR76 3000', { clipboard })
    expect(content).toBe('FR76 3000')
    await vi.advanceTimersByTimeAsync(59_000)
    expect(content).toBe('FR76 3000')
    await vi.advanceTimersByTimeAsync(1_000)
    expect(content).toBe('')

    await copySecret('secret two', { clipboard })
    content = 'a shopping list'
    await vi.advanceTimersByTimeAsync(60_000)
    expect(content).toBe('a shopping list')
  })

  it('clears anyway when the page may not read the clipboard', async () => {
    vi.useFakeTimers()
    let content = ''
    const clipboard = {
      writeText: vi.fn(async (t: string) => void (content = t)),
      readText: vi.fn(async () => {
        throw new Error('denied')
      }),
    }
    await copySecret('FR76 3000', { clipboard })
    await vi.advanceTimersByTimeAsync(60_000)
    expect(content).toBe('')
  })
})
