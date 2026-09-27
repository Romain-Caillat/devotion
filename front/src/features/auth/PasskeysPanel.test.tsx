import { describe, it, expect, vi, beforeEach } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'

const listPasskeys = vi.fn()
const passkeyRegistrationOptions = vi.fn()
const registerPasskey = vi.fn()
const renamePasskey = vi.fn()
const removePasskey = vi.fn()
const stepUpOptions = vi.fn()
vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return {
    ApiError: actual.ApiError,
    tooManyAttemptsMessage: actual.tooManyAttemptsMessage,
    listPasskeys: (...a: unknown[]) => listPasskeys(...a),
    passkeyRegistrationOptions: (...a: unknown[]) => passkeyRegistrationOptions(...a),
    registerPasskey: (...a: unknown[]) => registerPasskey(...a),
    renamePasskey: (...a: unknown[]) => renamePasskey(...a),
    removePasskey: (...a: unknown[]) => removePasskey(...a),
    stepUpOptions: (...a: unknown[]) => stepUpOptions(...a),
  }
})

const getPasskey = vi.fn()
const createPasskey = vi.fn()
vi.mock('@/lib/webauthn', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/webauthn')>()
  return {
    ...actual,
    passkeysSupported: () => true,
    getPasskey: (...a: unknown[]) => getPasskey(...a),
    createPasskey: (...a: unknown[]) => createPasskey(...a),
  }
})

const toastError = vi.fn()
vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: (m: string) => toastError(m) } }))

import { ApiError } from '@/lib/api'
import { PasskeysPanel } from './PasskeysPanel'

const phone = { id: 'p1', name: 'Phone', createdAt: '2026-09-01T10:00:00Z', lastUsedAt: null }

beforeEach(() => {
  for (const m of [
    listPasskeys,
    passkeyRegistrationOptions,
    registerPasskey,
    renamePasskey,
    removePasskey,
    stepUpOptions,
    getPasskey,
    createPasskey,
    toastError,
  ]) {
    m.mockReset()
  }
  stepUpOptions.mockResolvedValue({ ceremonyId: 'su', options: { publicKey: {} } })
  getPasskey.mockResolvedValue({ id: 'old' })
  passkeyRegistrationOptions.mockResolvedValue({ ceremonyId: 'reg', options: { publicKey: {} } })
  createPasskey.mockResolvedValue({ id: 'new' })
  registerPasskey.mockResolvedValue({ ...phone, id: 'p2', name: 'YubiKey' })
})

async function addNamed(name: string) {
  fireEvent.click(await screen.findByRole('button', { name: /add a passkey/i }))
  fireEvent.change(screen.getByPlaceholderText(/iphone, yubikey/i), { target: { value: name } })
  fireEvent.click(screen.getByRole('button', { name: /^add$/i }))
}

describe('PasskeysPanel (access/sign-in-without-password)', () => {
  it('adding a second passkey first proves one already held', async () => {
    listPasskeys.mockResolvedValue([phone])
    render(<PasskeysPanel />)
    expect(await screen.findByText('Phone')).toBeInTheDocument()
    await addNamed('YubiKey')
    await waitFor(() => expect(registerPasskey).toHaveBeenCalledWith('reg', { id: 'new' }, 'YubiKey'))
    expect(stepUpOptions).toHaveBeenCalledWith('add_passkey')
    expect(passkeyRegistrationOptions).toHaveBeenCalledWith({ ceremonyId: 'su', credential: { id: 'old' } })
  })

  it('the first passkey of an account needs no prior check', async () => {
    listPasskeys.mockResolvedValue([])
    render(<PasskeysPanel />)
    await addNamed('Laptop')
    await waitFor(() => expect(registerPasskey).toHaveBeenCalled())
    expect(stepUpOptions).not.toHaveBeenCalled()
    expect(passkeyRegistrationOptions).toHaveBeenCalledWith(undefined)
  })

  it('removing the only way in is refused with an explanation', async () => {
    listPasskeys.mockResolvedValue([phone])
    removePasskey.mockRejectedValue(new ApiError('Insufficient role.', 'LAST_PASSKEY', undefined, 403))
    render(<PasskeysPanel />)
    fireEvent.click(await screen.findByRole('button', { name: /^remove$/i }))
    const confirm = await screen.findAllByRole('button', { name: /^remove$/i })
    fireEvent.click(confirm[confirm.length - 1])
    await waitFor(() => expect(toastError).toHaveBeenCalledWith(expect.stringMatching(/only way to sign in/i)))
  })

  it('Remove stays visible; Rename is in the row menu and saves the new name', async () => {
    listPasskeys.mockResolvedValue([phone])
    renamePasskey.mockResolvedValue(undefined)
    render(<PasskeysPanel />)
    const row = (await screen.findByText('Phone')).closest('li') as HTMLElement
    expect(screen.getByRole('button', { name: /^remove$/i })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /^rename$/i })).toBeNull()
    fireEvent.contextMenu(row)
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Rename' }))
    const field = await screen.findByRole('textbox', { name: 'Passkey name' })
    fireEvent.change(field, { target: { value: 'Work phone' } })
    fireEvent.keyDown(field, { key: 'Enter' })
    await waitFor(() => expect(renamePasskey).toHaveBeenCalledWith('p1', 'Work phone'))
  })
})
