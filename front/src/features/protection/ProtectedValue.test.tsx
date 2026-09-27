/**
 * access/enforce-encryption-tiers — the protected cell and the protect
 * dialog, against the real WebCrypto and the real unlock session; only
 * the passkey gesture and the server are stand-ins.
 */
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { importDataKey } from '@/lib/crypto/keys'
import { unlockSession } from '@/lib/crypto/session'
import { type Envelope, decryptValue, encryptValue } from '@/lib/crypto/values'

const RAW = new Uint8Array(32).fill(7)

const mocks = vi.hoisted(() => ({
  unlockWithPasskey: vi.fn(),
  createLevelKey: vi.fn(),
  listKeyCopies: vi.fn(),
  toast: { error: vi.fn(), success: vi.fn(), message: vi.fn() },
}))
vi.mock('@/lib/crypto/unlock', async (orig) => ({
  ...(await orig<typeof import('@/lib/crypto/unlock')>()),
  unlockWithPasskey: mocks.unlockWithPasskey,
}))
vi.mock('@/lib/crypto/enrol', async (orig) => ({
  ...(await orig<typeof import('@/lib/crypto/enrol')>()),
  createLevelKey: mocks.createLevelKey,
}))
vi.mock('@/lib/api', async (orig) => ({
  ...(await orig<typeof import('@/lib/api')>()),
  listKeyCopies: mocks.listKeyCopies,
}))
vi.mock('sonner', () => ({ toast: mocks.toast }))

import { ProtectedValue } from './ProtectedValue'
import { ProtectDialog } from './ProtectDialog'

const secretCopy = { level: 'secret', keyVersion: 1, wrapper: 'passkey', credentialId: 'c' }

async function sealed(value: unknown, preview?: string, level: 'secret' | 'yubikey' = 'secret'): Promise<Envelope> {
  return encryptValue(await importDataKey(RAW), { level, kv: 1 }, value, preview)
}

async function testKey() {
  return importDataKey(new Uint8Array(RAW))
}

beforeEach(() => {
  unlockSession.lockAll()
  mocks.unlockWithPasskey.mockReset().mockImplementation(async (level: 'secret' | 'yubikey') => {
    await unlockSession.unlock(level, new Uint8Array(RAW), 1)
  })
  mocks.createLevelKey.mockReset()
  mocks.listKeyCopies.mockReset().mockResolvedValue([secretCopy])
  Object.values(mocks.toast).forEach((f) => f.mockReset())
})

afterEach(() => {
  unlockSession.lockAll()
  delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__
})

describe('ProtectedValue', () => {
  it('shows the hint, asks for the passkey on Show, and masks again when the session locks', async () => {
    const env = await sealed('FR7630006000011234567890189', 'FR76 •••• 0189')
    render(<ProtectedValue type="text" value={env} onCommit={vi.fn()} ariaLabel="IBAN" />)

    expect(screen.getByText('FR76 •••• 0189')).toBeInTheDocument()
    expect(screen.queryByText('FR7630006000011234567890189')).toBeNull()

    fireEvent.click(screen.getByRole('button', { name: 'Show IBAN' }))
    expect(await screen.findByText('FR7630006000011234567890189')).toBeInTheDocument()
    expect(mocks.unlockWithPasskey).toHaveBeenCalledTimes(1)

    act(() => unlockSession.lockAll())
    await waitFor(() => expect(screen.queryByText('FR7630006000011234567890189')).toBeNull())
    expect(screen.getByText('FR76 •••• 0189')).toBeInTheDocument()
  })

  it('opens a second value without a second gesture while Secret is open', async () => {
    const a = await sealed('first')
    const b = await sealed('second')
    render(
      <>
        <ProtectedValue type="text" value={a} onCommit={vi.fn()} ariaLabel="A" />
        <ProtectedValue type="text" value={b} onCommit={vi.fn()} ariaLabel="B" />
      </>,
    )
    fireEvent.click(screen.getByRole('button', { name: 'Show A' }))
    await screen.findByText('first')
    fireEvent.click(screen.getByRole('button', { name: 'Show B' }))
    await screen.findByText('second')
    expect(mocks.unlockWithPasskey).toHaveBeenCalledTimes(1)
  })

  it('copies the clear value without showing it', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
    const env = await sealed(1234.5, undefined)
    render(<ProtectedValue type="number" value={env} onCommit={vi.fn()} ariaLabel="Code" />)

    fireEvent.click(screen.getByRole('button', { name: 'Copy Code without showing it' }))
    await waitFor(() => expect(writeText).toHaveBeenCalledWith('1234.5'))
    expect(screen.queryByText(/1234/)).toBeNull()
  })

  it('in the browser, a YubiKey value offers the app and never asks for a key', async () => {
    const env = await sealed('passport', 'exp. 2031', 'yubikey')
    render(<ProtectedValue type="text" value={env} onCommit={vi.fn()} ariaLabel="Passport" />)

    expect(screen.getByRole('button', { name: 'Open in the app' })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Show Passport' })).toBeNull()
    expect(screen.queryByRole('button', { name: /Copy Passport/ })).toBeNull()
    expect(mocks.unlockWithPasskey).not.toHaveBeenCalled()
  })

  it('in the installed app, a YubiKey value opens with the key', async () => {
    ;(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {}
    const env = await sealed('passport', 'exp. 2031', 'yubikey')
    render(<ProtectedValue type="text" value={env} onCommit={vi.fn()} ariaLabel="Passport" />)

    fireEvent.click(screen.getByRole('button', { name: 'Show Passport' }))
    expect(await screen.findByText('passport')).toBeInTheDocument()
    expect(mocks.unlockWithPasskey).toHaveBeenCalledWith('yubikey', expect.anything())
  })

  it('in the installed app, every YubiKey value asks for the key again', async () => {
    ;(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {}
    const a = await sealed('first', undefined, 'yubikey')
    const b = await sealed('second', undefined, 'yubikey')
    render(
      <>
        <ProtectedValue type="text" value={a} onCommit={vi.fn()} ariaLabel="A" />
        <ProtectedValue type="text" value={b} onCommit={vi.fn()} ariaLabel="B" />
      </>,
    )
    fireEvent.click(screen.getByRole('button', { name: 'Show A' }))
    await screen.findByText('first')
    fireEvent.click(screen.getByRole('button', { name: 'Show B' }))
    await screen.findByText('second')
    expect(mocks.unlockWithPasskey).toHaveBeenCalledTimes(2)
  })

  it('Enter in the dialog does not reach an enclosing new row', async () => {
    const rowKeyDown = vi.fn()
    render(
      <div onKeyDown={rowKeyDown}>
        <ProtectedValue type="text" columnLevel="secret" value={null} onCommit={vi.fn()} ariaLabel="IBAN" />
      </div>,
    )
    fireEvent.click(screen.getByRole('button', { name: 'Edit IBAN' }))
    const input = await screen.findByLabelText('Value')
    fireEvent.keyDown(input, { key: 'Enter' })
    expect(rowKeyDown).not.toHaveBeenCalled()
  })

  it('a keyless reader sees the hint only', () => {
    render(
      <ProtectedValue
        type="text"
        value={{ v: 1, level: 'secret', preview: '•••• 4521', redacted: true }}
        onCommit={vi.fn()}
        ariaLabel="IBAN"
      />,
    )
    expect(screen.getByText('•••• 4521')).toBeInTheDocument()
    expect(screen.queryByRole('button')).toBeNull()
  })

  it('an edit is encrypted before it is committed', async () => {
    const onCommit = vi.fn()
    const env = await sealed('old number', 'old')
    render(<ProtectedValue type="text" columnLevel="secret" value={env} onCommit={onCommit} ariaLabel="Card" />)

    fireEvent.click(screen.getByRole('button', { name: 'Edit Card' }))
    const input = (await screen.findByLabelText('Value')) as HTMLInputElement
    expect(input.value).toBe('old number')
    fireEvent.change(input, { target: { value: '4970 1111 2222 3333' } })
    fireEvent.change(screen.getByLabelText('Clear hint'), { target: { value: '•••• 3333' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))

    await waitFor(() => expect(onCommit).toHaveBeenCalledTimes(1))
    const sent = onCommit.mock.calls[0][0] as Envelope
    expect(JSON.stringify(sent)).not.toContain('4970')
    expect(sent.preview).toBe('•••• 3333')
    expect(await decryptValue(await testKey(), sent)).toBe('4970 1111 2222 3333')
  })
})

describe('ProtectDialog', () => {
  it('warns that the clear value is erased from history and trash but kept by backups', () => {
    render(
      <ProtectDialog open onOpenChange={vi.fn()} type="text" initialValue="clear" replacesClearValue onSealed={vi.fn()} />,
    )
    expect(screen.getByText(/erased from history and trash/)).toHaveTextContent(/Backups already made keep it/)
  })

  it('the first protected value creates the level key with the passkey, then encrypts under it', async () => {
    mocks.listKeyCopies.mockResolvedValue([])
    const { CryptoError } = await import('@/lib/crypto/errors')
    mocks.unlockWithPasskey.mockRejectedValue(new CryptoError('NO_KEY_COPY'))
    let wrapped: Uint8Array | null = null
    mocks.createLevelKey.mockImplementation(async (level: 'secret' | 'yubikey') => {
      expect(level).toBe('secret')
      const raw = crypto.getRandomValues(new Uint8Array(32))
      wrapped = new Uint8Array(raw)
      await unlockSession.unlock(level, raw, 1)
    })
    const onSealed = vi.fn()
    render(<ProtectDialog open onOpenChange={vi.fn()} type="date" onSealed={onSealed} />)

    expect(await screen.findByText(/becomes its key/)).toBeInTheDocument()
    fireEvent.change(screen.getByLabelText('Value'), { target: { value: '2031-03-14' } })
    fireEvent.change(screen.getByLabelText('Clear hint'), { target: { value: '2031-03-14' } })
    fireEvent.click(screen.getByRole('button', { name: 'Protect' }))

    await waitFor(() => expect(onSealed).toHaveBeenCalledTimes(1))
    const env = onSealed.mock.calls[0][0] as Envelope
    expect(wrapped).not.toBeNull()
    expect(wrapped!.some((b) => b !== 0)).toBe(true)
    // The value opens with exactly the key that was wrapped for the passkey.
    expect(await decryptValue(await importDataKey(wrapped!), env)).toBe('2031-03-14T00:00:00Z')
    expect(env.preview).toBe('2031-03-14T00:00:00Z')
    expect(unlockSession.isUnlocked('secret')).toBe(true)
  })

  it('in the browser, YubiKey cannot be chosen', () => {
    render(<ProtectDialog open onOpenChange={vi.fn()} type="text" onSealed={vi.fn()} />)
    expect(screen.getByRole('radio', { name: /YubiKey/ })).toBeDisabled()
    expect(screen.getByText(/open only in the installed app/)).toBeInTheDocument()
  })
})
