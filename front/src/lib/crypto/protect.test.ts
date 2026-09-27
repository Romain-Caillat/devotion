import { beforeEach, describe, expect, it, vi } from 'vitest'
import { isCryptoError } from './errors'
import { UnlockSession } from './session'

const mocks = vi.hoisted(() => ({
  unlockWithPasskey: vi.fn(),
  createLevelKey: vi.fn(),
  listKeyCopies: vi.fn(),
}))
vi.mock('./unlock', async (orig) => ({
  ...(await orig<typeof import('./unlock')>()),
  unlockWithPasskey: mocks.unlockWithPasskey,
}))
vi.mock('./enrol', () => ({ createLevelKey: mocks.createLevelKey }))
vi.mock('../api', () => ({ listKeyCopies: mocks.listKeyCopies }))

import { CryptoError } from './errors'
import { cellClearValue, ensureUnlocked } from './protect'

const existing = [{ level: 'secret', keyVersion: 1, wrapper: 'passkey', credentialId: 'c' }]

beforeEach(() => {
  mocks.unlockWithPasskey.mockReset()
  mocks.createLevelKey.mockReset()
  mocks.listKeyCopies.mockReset().mockResolvedValue(existing)
})

describe('ensureUnlocked', () => {
  it('two fields asking at once share one passkey prompt', async () => {
    const session = new UnlockSession({ installedApp: () => false })
    let release!: () => void
    mocks.unlockWithPasskey.mockImplementation(async () => {
      await new Promise<void>((r) => (release = r))
      await session.unlock('secret', new Uint8Array(32).fill(3), 1)
    })
    const a = ensureUnlocked('secret', { session })
    const b = ensureUnlocked('secret', { session })
    await vi.waitFor(() => expect(release).toBeTypeOf('function'))
    release()
    const [ka, kb] = await Promise.all([a, b])
    expect(mocks.unlockWithPasskey).toHaveBeenCalledTimes(1)
    expect(ka.key).toBe(kb.key)
  })

  it('never creates a second key when the passkey used simply holds no copy', async () => {
    const session = new UnlockSession({ installedApp: () => false })
    mocks.unlockWithPasskey.mockRejectedValue(new CryptoError('NO_KEY_COPY'))
    const err = await ensureUnlocked('secret', { session, create: true }).catch((e: unknown) => e)
    expect(isCryptoError(err, 'NO_KEY_COPY')).toBe(true)
    expect(mocks.createLevelKey).not.toHaveBeenCalled()
  })

  it('refuses YubiKey in the browser without asking for anything', async () => {
    const session = new UnlockSession({ installedApp: () => false })
    const err = await ensureUnlocked('yubikey', { session, create: true }).catch((e: unknown) => e)
    expect(isCryptoError(err, 'YUBIKEY_NEEDS_APP')).toBe(true)
    expect(mocks.unlockWithPasskey).not.toHaveBeenCalled()
  })
})

describe('cellClearValue', () => {
  it('reads the hint of a protected cell, never its ciphertext', () => {
    const env = { v: 1, level: 'secret', alg: 'A256GCM', kv: 1, iv: 'x', ct: 'SECRET', preview: '2031-03-14T00:00:00Z' }
    expect(cellClearValue(env)).toBe('2031-03-14T00:00:00Z')
    expect(cellClearValue({ ...env, preview: undefined })).toBeUndefined()
    expect(cellClearValue({ v: 1, level: 'yubikey', preview: 'x', redacted: true })).toBe('x')
    expect(cellClearValue('plain')).toBe('plain')
  })
})
