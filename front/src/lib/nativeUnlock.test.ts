/**
 * access/unlock-in-installed-app — the Mac app's YubiKey and Touch ID,
 * with the Rust side faked. The fake key hashes like CTAP2 `hmac-secret`:
 * a copy made by the browser must open here.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { b64url, fromB64url, fromUtf8 } from './crypto/bytes'
import { keyIdOf } from './crypto/keys'
import { checkedRpId, isMacApp, openWithTouchId, prfSalt, yubiKeyPrompt } from './nativeUnlock'
import { resetServerOriginForTests, SERVER_ORIGIN_KEY } from './serverOrigin'
import { getPasskeyDetailed, isPasskeyCancel } from './webauthn'

const MAC = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15'
const invoke = vi.fn()

beforeEach(() => {
  localStorage.setItem(SERVER_ORIGIN_KEY, 'https://home.example.org')
  resetServerOriginForTests()
  vi.stubGlobal('__TAURI_INTERNALS__', { invoke })
  vi.stubGlobal('navigator', { ...navigator, userAgent: MAC, maxTouchPoints: 0 })
})
afterEach(() => {
  vi.unstubAllGlobals()
  localStorage.clear()
  resetServerOriginForTests()
  invoke.mockReset()
})

/** Types `pin` as soon as the prompt asks. */
function typePin(pin: string | null) {
  const stop = yubiKeyPrompt.subscribe(() => {
    const p = yubiKeyPrompt.get()
    if (p?.step !== 'pin') return
    stop()
    if (pin === null) p.cancel()
    else p.submit(pin)
  })
}

const options = {
  publicKey: { challenge: 'AAE', rpId: 'home.example.org', allowCredentials: [{ type: 'public-key', id: 'AQ' }, { type: 'public-key', id: 'Ag' }] },
}

describe('the YubiKey in the Mac app', () => {
  it('hashes a PRF salt as WebAuthn does', async () => {
    // Computed apart: SHA-256("WebAuthn PRF" || 0x00 || 32 zero bytes).
    expect(b64url(await prfSalt(new Uint8Array(32)))).toBe('TyTJIh4O07dktFWKDYgOzqCBF9YvK9wTrixsPqZi46E')
  })

  it('asks for the passkeys of the server only', () => {
    const origin = 'https://home.example.org'
    expect(checkedRpId(undefined, origin)).toBe('home.example.org')
    expect(checkedRpId('example.org', origin)).toBe('example.org')
    for (const other of ['bank.example', 'org', 'e.example.org', 'ample.org']) {
      expect(() => checkedRpId(other, origin)).toThrow()
    }
  })

  it('gives each passkey its own salts and builds what the server verifies', async () => {
    invoke.mockResolvedValue({ credentialId: 'Ag', authenticatorData: 'Aw', signature: 'BA', userHandle: '', outputs: ['BQ', 'Bg'] })
    typePin('123456')
    const a = new Uint8Array(32).fill(1)
    const b = new Uint8Array(32).fill(2)
    const answer = await getPasskeyDetailed(options, {
      prf: { evalByCredential: { AQ: { first: a }, Ag: { first: a, second: b } } },
    } as AuthenticationExtensionsClientInputs)
    const [command, args] = invoke.mock.calls[0]
    expect(command).toBe('security_key_assert')
    expect(args).toMatchObject({ rpId: 'home.example.org', pin: '123456' })
    const [sa, sb] = [b64url(await prfSalt(a)), b64url(await prfSalt(b))]
    expect(args.credentials).toEqual([{ id: 'AQ', salts: [sa] }, { id: 'Ag', salts: [sa, sb] }])
    expect(JSON.parse(fromUtf8(fromB64url(args.clientData)))).toEqual({
      type: 'webauthn.get',
      challenge: 'AAE',
      origin: 'https://home.example.org',
      crossOrigin: false,
    })
    expect(answer.credential.response.clientDataJSON).toBe(args.clientData)
    expect(answer.credential.response.userHandle).toBeNull()
    expect(answer).toMatchObject({ credentialId: 'Ag', attachment: 'cross-platform' })
    expect([b64url(answer.prf!), b64url(answer.prfSecond!)]).toEqual(['BQ', 'Bg'])
    expect(yubiKeyPrompt.get()).toBeNull()
  })

  it('a closed PIN form is a cancel, and the key hears nothing', async () => {
    typePin(null)
    const err = await getPasskeyDetailed(options).catch((e: unknown) => e)
    expect(isPasskeyCancel(err)).toBe(true)
    expect(invoke).not.toHaveBeenCalled()
    expect(yubiKeyPrompt.get()).toBeNull()
  })

  it('says why the key refused', async () => {
    invoke.mockRejectedValue('YUBIKEY_PIN_WRONG')
    typePin('0000')
    await expect(getPasskeyDetailed(options)).rejects.toMatchObject({ code: 'YUBIKEY_PIN_WRONG' })
    invoke.mockRejectedValue('YUBIKEY_FAILED: read error')
    typePin('0000')
    await expect(getPasskeyDetailed(options)).rejects.toMatchObject({ code: 'YUBIKEY_FAILED' })
  })

  it('leaves the iPad and the browser alone', () => {
    vi.stubGlobal('navigator', { ...navigator, userAgent: MAC, maxTouchPoints: 5 })
    expect(isMacApp()).toBe(false)
    vi.unstubAllGlobals()
    expect(isMacApp()).toBe(false)
  })
})

describe('Touch ID in the Mac app', () => {
  const raw = new Uint8Array(32).fill(7)
  const mac = (open: () => Promise<string>) =>
    invoke.mockImplementation((cmd: string) => (cmd === 'touch_id_has' ? Promise.resolve(true) : open()))

  it('gives back the key it kept', async () => {
    mac(async () => b64url(raw))
    expect(await openWithTouchId(await keyIdOf(raw), 'why')).toEqual(raw)
  })

  it('a cancel stops; anything else falls back to the YubiKey', async () => {
    const keyId = await keyIdOf(raw)
    mac(() => Promise.reject('CANCELLED'))
    expect(isPasskeyCancel(await openWithTouchId(keyId, 'why').catch((e: unknown) => e))).toBe(true)
    mac(() => Promise.reject('TOUCH_ID_UNAVAILABLE'))
    expect(await openWithTouchId(keyId, 'why')).toBeNull()
    mac(async () => b64url(new Uint8Array(32)))
    expect(await openWithTouchId(keyId, 'why')).toBeNull()
  })
})

describe('Face ID in the iPhone app', () => {
  const raw = new Uint8Array(32).fill(7)
  const iphone = (has: boolean, open: () => Promise<string>) => {
    vi.stubGlobal('navigator', { ...navigator, userAgent: 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)', maxTouchPoints: 5 })
    invoke.mockImplementation((cmd: string) => (cmd === 'touch_id_has' ? Promise.resolve(has) : open()))
  }

  it('gives back the key it kept', async () => {
    iphone(true, async () => b64url(raw))
    expect(await openWithTouchId(await keyIdOf(raw), 'why')).toEqual(raw)
  })

  it('says why it stays closed: nothing else can open it there', async () => {
    const keyId = await keyIdOf(raw)
    iphone(false, async () => '')
    await expect(openWithTouchId(keyId, 'why')).rejects.toMatchObject({ code: 'FACE_ID_NOT_SET_UP' })
    iphone(true, () => Promise.reject('TOUCH_ID_UNAVAILABLE'))
    await expect(openWithTouchId(keyId, 'why')).rejects.toMatchObject({ code: 'FACE_ID_UNAVAILABLE' })
    iphone(true, async () => b64url(new Uint8Array(32)))
    await expect(openWithTouchId(keyId, 'why')).rejects.toMatchObject({ code: 'FACE_ID_UNAVAILABLE' })
    iphone(true, () => Promise.reject('CANCELLED'))
    expect(isPasskeyCancel(await openWithTouchId(keyId, 'why').catch((e: unknown) => e))).toBe(true)
  })

  it('never asks the system for a passkey it would refuse', async () => {
    iphone(true, async () => '')
    await expect(getPasskeyDetailed(options)).rejects.toMatchObject({ code: 'PASSKEY_NOT_ON_IPHONE' })
  })
})
