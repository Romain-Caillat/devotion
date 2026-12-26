/**
 * access/enforce-encryption-tiers — "Rendre ordinaire…": a protected
 * value, or a whole protected column, decrypted on this device and
 * written back readable. Real WebCrypto and unlock session; only the
 * passkey gesture and the server are stand-ins.
 */
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { importDataKey } from '@/lib/crypto/keys'
import { unlockSession } from '@/lib/crypto/session'
import { type Envelope, encryptValue } from '@/lib/crypto/values'
import type { Block } from '@/lib/types'

const RAW = new Uint8Array(32).fill(3)

const mocks = vi.hoisted(() => ({
  unlockWithPasskey: vi.fn(),
  listCollectionEntries: vi.fn(),
  writeOrdinaryValue: vi.fn(),
  setPropertyProtection: vi.fn(),
  writesQueued: vi.fn(),
  stepUpOptions: vi.fn(),
  getPasskey: vi.fn(),
  calls: [] as string[],
  toast: { error: vi.fn(), success: vi.fn(), message: vi.fn() },
}))
vi.mock('@/lib/crypto/unlock', async (orig) => ({
  ...(await orig<typeof import('@/lib/crypto/unlock')>()),
  unlockWithPasskey: mocks.unlockWithPasskey,
}))
vi.mock('@/lib/api', async (orig) => ({
  ...(await orig<typeof import('@/lib/api')>()),
  listKeyCopies: vi.fn().mockResolvedValue([{ level: 'secret', keyVersion: 1, wrapper: 'passkey', credentialId: 'c' }]),
  listCollectionEntries: mocks.listCollectionEntries,
  writeOrdinaryValue: mocks.writeOrdinaryValue,
  setPropertyProtection: mocks.setPropertyProtection,
  stepUpOptions: mocks.stepUpOptions,
  getBlocksByIds: vi.fn().mockResolvedValue([]),
}))
vi.mock('@/lib/webauthn', async (orig) => ({
  ...(await orig<typeof import('@/lib/webauthn')>()),
  getPasskey: mocks.getPasskey,
}))
vi.mock('@/lib/useBlockChangeSubscription', () => ({ useBlockChangeSubscription: vi.fn() }))
vi.mock('@/features/offline/writes', async (orig) => ({
  ...(await orig<typeof import('@/features/offline/writes')>()),
  writesQueued: mocks.writesQueued,
}))
vi.mock('sonner', () => ({ toast: mocks.toast }))

import { EntryPropertiesHeader } from '@/features/database/EntryPropertiesHeader'
import { makeColumnOrdinary } from './makeOrdinary'

async function sealed(value: unknown, level: 'secret' | 'yubikey' = 'secret', raw = RAW): Promise<Envelope> {
  return encryptValue(await importDataKey(new Uint8Array(raw)), { level, kv: 1 }, value, '•••• 0189')
}

function block(id: string, properties: Record<string, unknown>, type: 'page' | 'collection' = 'page'): Block {
  return {
    id,
    type,
    parentId: type === 'page' ? 'db' : null,
    sortOrder: 0,
    version: 1,
    properties,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-09-30T00:00:00Z',
    updatedAt: '2026-09-30T00:00:00Z',
  }
}

const schema = (protection?: 'secret' | 'yubikey') => [
  { name: 'Title', type: 'text' },
  { name: 'IBAN', type: 'text', ...(protection ? { protection } : {}) },
]

beforeEach(() => {
  unlockSession.lockAll()
  mocks.calls.length = 0
  mocks.unlockWithPasskey.mockReset().mockImplementation(async (level: 'secret' | 'yubikey') => {
    mocks.calls.push(`unlock ${level}`)
    await unlockSession.unlock(level, new Uint8Array(RAW), 1)
  })
  mocks.writeOrdinaryValue.mockReset().mockImplementation(async (id: string, name: string, clear: unknown) => {
    const values = { [name]: clear }
    mocks.calls.push(`write ${id} ${JSON.stringify(values)}`)
    return block(id, { title: id, values })
  })
  mocks.setPropertyProtection.mockReset().mockImplementation(async (_db: string, name: string, level: unknown) => {
    mocks.calls.push(`column ${name} ${level}`)
    return block('db', { title: 'Accounts', schema: schema() }, 'collection')
  })
  Object.values(mocks.toast).forEach((f) => f.mockReset())
  mocks.writesQueued.mockReset().mockReturnValue(false)
  mocks.stepUpOptions.mockReset().mockResolvedValue({ ceremonyId: 'lower-1', options: { publicKey: { challenge: 'AAE' } } })
  mocks.getPasskey.mockReset().mockImplementation(async (options: { publicKey?: { hints?: string[] } }) => {
    mocks.calls.push(`gesture${options.publicKey?.hints ? ` ${options.publicKey.hints.join(',')}` : ''}`)
    return { id: 'cred' }
  })
})
afterEach(() => {
  unlockSession.lockAll()
  delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__
})

describe('makeColumnOrdinary', () => {
  it('opens the level once, decrypts every value here, lowers the column, then writes each value back readable', async () => {
    mocks.listCollectionEntries.mockResolvedValue([
      block('a', { values: { IBAN: await sealed('FR7630006000011234567890189') } }),
      block('b', { values: {} }),
      block('c', { values: { IBAN: await sealed('DE89370400440532013000') } }),
    ])

    const result = await makeColumnOrdinary('db', { name: 'IBAN', protection: 'secret' })

    expect(mocks.calls).toEqual([
      'unlock secret',
      // The server asks a fresh gesture to lower the column.
      'gesture',
      'column IBAN null',
      'write a {"IBAN":"FR7630006000011234567890189"}',
      'write c {"IBAN":"DE89370400440532013000"}',
    ])
    expect(mocks.stepUpOptions).toHaveBeenCalledWith('lower_protection')
    expect(mocks.setPropertyProtection).toHaveBeenCalledWith('db', 'IBAN', null, {
      ceremonyId: 'lower-1',
      credential: { id: 'cred' },
    })
    expect(result.collection?.id).toBe('db')
    expect(result.entries.map((e) => e.id)).toEqual(['a', 'c'])
  })

  it('changes nothing when a value does not open on this device', async () => {
    mocks.listCollectionEntries.mockResolvedValue([
      block('a', { values: { IBAN: await sealed('one') } }),
      block('b', { values: { IBAN: await sealed('two', 'secret', new Uint8Array(32).fill(9)) } }),
    ])

    await expect(makeColumnOrdinary('db', { name: 'IBAN', protection: 'secret' })).rejects.toMatchObject({ code: 'WRONG_KEY' })
    expect(mocks.getPasskey).not.toHaveBeenCalled()
    expect(mocks.setPropertyProtection).not.toHaveBeenCalled()
    expect(mocks.writeOrdinaryValue).not.toHaveBeenCalled()
  })

  it('refuses a YubiKey column in the browser before anything changes', async () => {
    mocks.listCollectionEntries.mockResolvedValue([block('a', { values: { IBAN: await sealed('one', 'yubikey') } })])

    await expect(makeColumnOrdinary('db', { name: 'IBAN', protection: 'yubikey' })).rejects.toMatchObject({
      code: 'YUBIKEY_NEEDS_APP',
    })
    expect(mocks.unlockWithPasskey).not.toHaveBeenCalled()
    expect(mocks.setPropertyProtection).not.toHaveBeenCalled()
    expect(mocks.writeOrdinaryValue).not.toHaveBeenCalled()
  })
})

describe('"Make ordinary…" on a field', () => {
  async function openMenu() {
    fireEvent.contextMenu(screen.getByText('IBAN'))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Make ordinary…' }))
  }

  it('warns that the value becomes readable, then decrypts it here and saves it readable', async () => {
    const onEntryUpdated = vi.fn()
    const entry = block('e1', { title: 'Main account', values: { IBAN: await sealed('FR7630006000011234567890189') } })
    render(
      <EntryPropertiesHeader
        entry={entry}
        parent={block('db', { title: 'Accounts', schema: schema() }, 'collection')}
        onEntryUpdated={onEntryUpdated}
      />,
    )
    await openMenu()
    expect(await screen.findByRole('heading', { name: 'Make this field ordinary?' })).toBeInTheDocument()
    expect(screen.getByText(/read again by the server, search and the assistant/)).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Decrypt and make ordinary' }))
    await waitFor(() =>
      expect(mocks.writeOrdinaryValue).toHaveBeenCalledWith('e1', 'IBAN', 'FR7630006000011234567890189'),
    )
    expect(mocks.unlockWithPasskey).toHaveBeenCalledWith('secret', expect.anything())
    expect(mocks.setPropertyProtection).not.toHaveBeenCalled()
    await waitFor(() => expect(onEntryUpdated).toHaveBeenCalled())
  })

  it('in a protected column, offers the whole column and updates the database once it is done', async () => {
    const onParentUpdated = vi.fn()
    const onEntryUpdated = vi.fn()
    const value = await sealed('FR7630006000011234567890189')
    mocks.listCollectionEntries.mockResolvedValue([block('e1', { values: { IBAN: value } })])
    render(
      <EntryPropertiesHeader
        entry={block('e1', { title: 'Main account', values: { IBAN: value } })}
        parent={block('db', { title: 'Accounts', schema: schema('secret') }, 'collection')}
        onEntryUpdated={onEntryUpdated}
        onParentUpdated={onParentUpdated}
      />,
    )
    await openMenu()
    expect(await screen.findByRole('heading', { name: 'Make the column “IBAN” ordinary?' })).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Decrypt the whole column' }))
    await waitFor(() => expect(onParentUpdated).toHaveBeenCalled())
    expect(mocks.calls).toEqual([
      'unlock secret',
      'gesture',
      'column IBAN null',
      'write e1 {"IBAN":"FR7630006000011234567890189"}',
    ])
    expect(onEntryUpdated).toHaveBeenCalledWith(expect.objectContaining({ id: 'e1' }))
  })

  it('offline, refuses before the gesture and never queues the decrypted value', async () => {
    mocks.writesQueued.mockReturnValue(true)
    const onEntryUpdated = vi.fn()
    render(
      <EntryPropertiesHeader
        entry={block('e1', { title: 'Main account', values: { IBAN: await sealed('FR7630006000011234567890189') } })}
        parent={block('db', { title: 'Accounts', schema: schema() }, 'collection')}
        onEntryUpdated={onEntryUpdated}
      />,
    )
    await openMenu()
    fireEvent.click(await screen.findByRole('button', { name: 'Decrypt and make ordinary' }))
    expect(await screen.findByRole('alert')).toHaveTextContent(/needs the server/)
    expect(mocks.unlockWithPasskey).not.toHaveBeenCalled()
    expect(mocks.writeOrdinaryValue).not.toHaveBeenCalled()
    expect(onEntryUpdated).not.toHaveBeenCalled()
    expect(mocks.toast.success).not.toHaveBeenCalled()
  })

  it('a YubiKey value stays closed in the browser', async () => {
    render(
      <EntryPropertiesHeader
        entry={block('e1', { title: 'Main account', values: { IBAN: await sealed('x', 'yubikey') } })}
        parent={block('db', { title: 'Accounts', schema: schema() }, 'collection')}
        onEntryUpdated={vi.fn()}
      />,
    )
    await openMenu()
    expect(await screen.findByRole('button', { name: 'Decrypt and make ordinary' })).toBeDisabled()
    expect(screen.getByText(/open only in the installed app/i)).toBeInTheDocument()
  })
})
