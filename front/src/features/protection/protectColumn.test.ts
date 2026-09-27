import { beforeEach, describe, expect, it, vi } from 'vitest'
import { importDataKey } from '@/lib/crypto/keys'
import { unlockSession } from '@/lib/crypto/session'
import { type Envelope, decryptValue, encryptValue } from '@/lib/crypto/values'

const RAW = new Uint8Array(32).fill(9)

const mocks = vi.hoisted(() => ({
  listCollectionEntries: vi.fn(),
  updateEntryValues: vi.fn(),
  setPropertyProtection: vi.fn(),
  unlockWithPasskey: vi.fn(),
  calls: [] as string[],
}))
vi.mock('@/lib/api', async (orig) => ({
  ...(await orig<typeof import('@/lib/api')>()),
  listCollectionEntries: mocks.listCollectionEntries,
  updateEntryValues: mocks.updateEntryValues,
  setPropertyProtection: mocks.setPropertyProtection,
  listKeyCopies: vi.fn().mockResolvedValue([{ level: 'secret', keyVersion: 1, wrapper: 'passkey', credentialId: 'c' }]),
}))
vi.mock('@/lib/crypto/unlock', async (orig) => ({
  ...(await orig<typeof import('@/lib/crypto/unlock')>()),
  unlockWithPasskey: mocks.unlockWithPasskey,
}))

import { ApiError } from '@/lib/api'
import { protectColumn } from './protectColumn'

const entry = (id: string, value: unknown) => ({ id, properties: { values: value === undefined ? {} : { IBAN: value } } })

beforeEach(() => {
  unlockSession.lockAll()
  mocks.calls.length = 0
  mocks.unlockWithPasskey.mockReset().mockImplementation(async () => {
    await unlockSession.unlock('secret', new Uint8Array(RAW), 1)
  })
  mocks.updateEntryValues.mockReset().mockImplementation(async (id: string) => {
    mocks.calls.push(`patch ${id}`)
    return {}
  })
  mocks.setPropertyProtection.mockReset().mockImplementation(async () => {
    mocks.calls.push('raise')
    return { id: 'db' }
  })
})

describe('protectColumn', () => {
  it('encrypts every clear value on the device before raising the column', async () => {
    const already = await encryptValue(await importDataKey(new Uint8Array(RAW)), { level: 'secret', kv: 1 }, 'x')
    mocks.listCollectionEntries.mockResolvedValue([
      entry('a', 'FR7630006000011234567890189'),
      entry('b', null),
      entry('c', already),
      entry('d', 'DE89370400440532013000'),
      entry('e', undefined),
    ])

    await protectColumn('db', { name: 'IBAN', type: 'text' }, 'secret', { preview: 'last4' })

    expect(mocks.calls).toEqual(['patch a', 'patch d', 'raise'])
    const key = await importDataKey(new Uint8Array(RAW))
    const sentA = mocks.updateEntryValues.mock.calls[0][1].IBAN as Envelope
    expect(JSON.stringify(sentA)).not.toContain('1234567890')
    expect(sentA.preview).toBe('•••• 0189')
    expect(await decryptValue(key, sentA)).toBe('FR7630006000011234567890189')
    expect(mocks.setPropertyProtection).toHaveBeenCalledWith('db', 'IBAN', 'secret')
  })

  it('a value written meanwhile gets one more pass before the column is raised', async () => {
    mocks.listCollectionEntries
      .mockResolvedValueOnce([entry('a', 'one')])
      .mockResolvedValueOnce([entry('z', 'late')])
    mocks.setPropertyProtection
      .mockImplementationOnce(async () => {
        mocks.calls.push('refused')
        throw new ApiError('Insufficient role.', 'CLEAR_VALUES_REMAIN')
      })
      .mockImplementationOnce(async () => {
        mocks.calls.push('raise')
        return { id: 'db' }
      })

    await protectColumn('db', { name: 'IBAN', type: 'text' }, 'secret')

    expect(mocks.calls).toEqual(['patch a', 'refused', 'patch z', 'raise'])
  })

  it('stops without raising when a value cannot be saved', async () => {
    mocks.listCollectionEntries.mockResolvedValue([entry('a', 'one'), entry('b', 'two')])
    mocks.updateEntryValues.mockRejectedValueOnce(new Error('offline'))

    await expect(protectColumn('db', { name: 'IBAN', type: 'text' }, 'secret')).rejects.toThrow('offline')
    expect(mocks.setPropertyProtection).not.toHaveBeenCalled()
  })

  it('never keeps a hint for a date column: it would be the date itself', async () => {
    mocks.listCollectionEntries.mockResolvedValue([entry('a', '2031-03-14T00:00:00Z')])
    await protectColumn('db', { name: 'IBAN', type: 'date' }, 'secret', { preview: 'last4' })
    const sent = mocks.updateEntryValues.mock.calls[0][1].IBAN as Envelope
    expect(sent.preview).toBeUndefined()
  })
})
