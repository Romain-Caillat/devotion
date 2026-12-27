import { beforeEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import type { KeyCopy, Passkey } from '@/lib/api'

const listPasskeys = vi.fn()
const listKeyCopies = vi.fn()
vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return {
    ApiError: actual.ApiError,
    tooManyAttemptsMessage: actual.tooManyAttemptsMessage,
    listPasskeys: () => listPasskeys(),
    listKeyCopies: () => listKeyCopies(),
  }
})

const setUpProtection = vi.fn()
const createRecoveryCard = vi.fn()
const grantPasskey = vi.fn()
vi.mock('@/lib/crypto/enrol', () => ({
  setUpProtection: (...a: unknown[]) => setUpProtection(...a),
  createRecoveryCard: (...a: unknown[]) => createRecoveryCard(...a),
  addBackupYubiKey: vi.fn(),
  grantPasskey: (...a: unknown[]) => grantPasskey(...a),
}))
vi.mock('@/lib/webauthn', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/webauthn')>()),
  passkeysSupported: () => true,
}))
vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: vi.fn() } }))

import { CryptoError } from '@/lib/crypto/errors'
import { ProtectionPanel } from './ProtectionPanel'

const passkey = (id: string, name: string): Passkey => ({ id, name, createdAt: '2026-09-01T10:00:00Z', lastUsedAt: null })
const copy = (level: 'secret' | 'yubikey', passkeyId: string | null): KeyCopy => ({
  id: `${level}-${passkeyId}`,
  level,
  keyVersion: 1,
  keyId: 'k',
  wrapper: passkeyId ? 'passkey' : 'recovery',
  ...(passkeyId ? { passkeyId, credentialId: passkeyId } : { kdf: { alg: 'argon2id', m: 65536, t: 3, p: 1 } }),
  alg: 'A256GCM',
  salt: 's',
  iv: 'i',
  ct: 'c',
  createdAt: '2026-09-20T10:00:00Z',
})

beforeEach(() => {
  vi.clearAllMocks()
})

describe('ProtectionPanel', () => {
  it('turns protection on with this device, and says plainly when that passkey cannot open secrets', async () => {
    listPasskeys.mockResolvedValue([passkey('p1', 'MacBook')])
    listKeyCopies.mockResolvedValue([])
    setUpProtection.mockRejectedValue(new CryptoError('PRF_UNAVAILABLE'))
    render(<ProtectionPanel />)
    fireEvent.click(await screen.findByRole('button', { name: 'Turn on with Face ID or Touch ID' }))
    expect(setUpProtection).toHaveBeenCalledWith('platform')
    expect(await screen.findByRole('alert')).toHaveTextContent(/cannot open protected fields/i)
  })

  it('lists what opens each level and warns about a missing card and a lone YubiKey', async () => {
    listPasskeys.mockResolvedValue([passkey('p1', 'MacBook'), passkey('p2', 'YubiKey 5'), passkey('p3', 'Old phone')])
    listKeyCopies.mockResolvedValue([copy('secret', 'p1'), copy('secret', 'p2'), copy('yubikey', 'p2')])
    render(<ProtectionPanel />)
    const list = await screen.findByRole('list', { name: 'What opens your protected fields' })
    const row = (name: string) => within(list).getByText(name).parentElement!
    expect(row('MacBook')).toHaveTextContent('Opens Secret fields')
    expect(row('YubiKey 5')).toHaveTextContent('Opens Secret and YubiKey fields')
    expect(row('Old phone')).toHaveTextContent('Does not open protected fields yet')
    expect(row('Recovery card')).toHaveTextContent('No card yet')
    const warnings = screen.getByRole('status')
    expect(warnings).toHaveTextContent(/Without a recovery card/)
    expect(warnings).toHaveTextContent(/Only one YubiKey/)
  })

  it('opens straight on "Give a passkey access" when a failed unlock led here', async () => {
    listPasskeys.mockResolvedValue([passkey('p1', 'MacBook')])
    listKeyCopies.mockResolvedValue([copy('secret', 'p1')])
    window.history.pushState({}, '', '/settings?protection=grant#protection')
    try {
      render(<ProtectionPanel />)
      expect(await screen.findByText('Open with')).toBeInTheDocument()
      expect(screen.getByRole('button', { name: 'Give access' })).toBeInTheDocument()
    } finally {
      window.history.pushState({}, '', '/')
    }
  })

  it('on the iPhone, offers only Face ID, given by the recovery card', async () => {
    listPasskeys.mockResolvedValue([passkey('p1', 'MacBook')])
    listKeyCopies.mockResolvedValue([copy('secret', 'p1'), copy('secret', null)])
    vi.stubGlobal('__TAURI_INTERNALS__', { invoke: async () => false })
    vi.stubGlobal('navigator', { ...navigator, userAgent: 'iPhone', maxTouchPoints: 5 })
    try {
      render(<ProtectionPanel />)
      fireEvent.click(await screen.findByRole('button', { name: 'Turn on Face ID on this iPhone' }))
      expect(screen.queryByRole('radio')).toBeNull()
      fireEvent.change(screen.getByRole('textbox'), { target: { value: 'some words' } })
      fireEvent.click(screen.getByRole('button', { name: 'Turn on' }))
      await waitFor(() => expect(grantPasskey).toHaveBeenCalledWith({ kind: 'card', words: 'some words' }, 'platform'))
    } finally {
      vi.unstubAllGlobals()
    }
  })

  it('saves the card only once the words asked for are typed back right', async () => {
    listPasskeys.mockResolvedValue([passkey('p1', 'MacBook')])
    listKeyCopies.mockResolvedValue([copy('secret', 'p1')])
    createRecoveryCard.mockResolvedValue([])
    render(<ProtectionPanel />)
    fireEvent.click(await screen.findByRole('button', { name: 'Create the recovery card' }))
    fireEvent.click(await screen.findByRole('button', { name: 'Show the words' }))
    const words = within(screen.getByRole('list', { name: "The card's 24 words" }))
      .getAllByRole('listitem')
      .map((li) => li.lastElementChild!.textContent!)
    expect(words).toHaveLength(24)
    fireEvent.click(screen.getByRole('checkbox', { name: 'I printed or copied these words' }))
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }))

    const inputs = screen.getAllByRole('textbox')
    const asked = inputs.map((input) => Number(input.closest('label')!.textContent!.match(/Word (\d+)/)![1]) - 1)
    expect(new Set(asked).size).toBe(3)
    const save = screen.getByRole('button', { name: 'Check and save' })
    inputs.forEach((input, i) => fireEvent.change(input, { target: { value: words[asked[i]] } }))
    fireEvent.change(inputs[2], { target: { value: 'wrong' } })
    expect(save).toBeDisabled()
    expect(createRecoveryCard).not.toHaveBeenCalled()

    fireEvent.change(inputs[2], { target: { value: ` ${words[asked[2]].toUpperCase()} ` } })
    fireEvent.click(save)
    await waitFor(() => expect(createRecoveryCard).toHaveBeenCalledWith(words))
  })
})
