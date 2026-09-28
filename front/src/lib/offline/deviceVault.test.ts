import 'fake-indexeddb/auto'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('sonner', () => ({ toast: { error: vi.fn(), warning: vi.fn(), info: vi.fn() } }))

import { getPage, registerGuestToken, setDeviceMode, type DeviceSelf } from '../api'
import {
  activateDevice,
  deactivateDevice,
  deviceCreateEntry,
  deviceSelf,
  enqueueForDevice,
  forgetDeviceVault,
  rememberDeviceSelf,
  resetDeviceVaultForTests,
} from './deviceVault'
import { flush, pendingOps } from './outbox'
import { listKept, resetKeptForTests } from './kept'
import { keepAnswer, noteBlocks, requestKey, resetReadCacheForTests, servedFromVaultAt } from './readCache'
import { reportServerUnreachable, resetConnectivityForTests } from './connectivity'
import {
  currentVault,
  memoryVault,
  openVault,
  resetStoreForTests,
  setCurrentVault,
  setVaultReady,
  type Vault,
} from './store'
import { activateAccount, resetVaultSessionForTests } from './vaultSession'
import type { Block } from '../types'

let n = 0
const freshDevice = () => `dev-${Date.now()}-${n++}`

const DASH = 'dash-1'
const DB = 'db-1'
const OTHER = 'db-other'

function block(id: string, extra: Partial<Block> = {}): Block {
  return { id, type: 'page', parentId: null, properties: { title: `title of ${id}` }, ...extra } as Block
}

const dashboard = (sources: string[]) =>
  block(DASH, {
    type: 'dashboard',
    properties: {
      title: 'Kitchen',
      layout: sources.map((s, i) => ({ id: `w${i}`, type: 'list', dataSourceId: s, x: 0, y: 0, w: 2, h: 3, config: {} })),
    },
  } as Partial<Block>)

const self = (extra: Partial<DeviceSelf> = {}): DeviceSelf => ({
  id: 'd',
  name: 'Kitchen wall',
  allowedActions: [],
  dashboards: [{ id: DASH, title: 'Kitchen' }],
  databases: [DB],
  ...extra,
})

const envelope = { v: 1, level: 'secret', alg: 'A256GCM', kv: 1, iv: 'aXY=', ct: 'Y2lwaGVy' }

/** The ids of one store of the raw database. */
async function rawKeys(name: string, store: string): Promise<string[]> {
  const db: IDBDatabase = await new Promise((resolve, reject) => {
    const r = indexedDB.open(name)
    r.onsuccess = () => resolve(r.result)
    r.onerror = () => reject(r.error)
  })
  if (!db.objectStoreNames.contains(store)) {
    db.close()
    return []
  }
  const keys: IDBValidKey[] = await new Promise((resolve) => {
    const r = db.transaction(store).objectStore(store).getAllKeys()
    r.onsuccess = () => resolve(r.result)
  })
  db.close()
  return keys.map(String)
}

async function databaseNames(): Promise<string[]> {
  return (await indexedDB.databases()).map((d) => d.name ?? '')
}

const settle = () => new Promise((r) => setTimeout(r, 30))

function json(data: unknown, status = 200): Response {
  const body = status < 400 ? { data } : data
  return new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } })
}

let fetchMock: ReturnType<typeof vi.fn>

beforeEach(() => {
  resetStoreForTests()
  resetReadCacheForTests()
  resetConnectivityForTests()
  resetKeptForTests()
  resetVaultSessionForTests()
  resetDeviceVaultForTests()
  fetchMock = vi.fn()
  vi.stubGlobal('fetch', fetchMock)
})

afterEach(() => {
  deactivateDevice({ release: false })
  setDeviceMode(false)
  registerGuestToken(null)
  vi.unstubAllGlobals()
})

describe('wall screen vault', () => {
  it('keeps only its dashboards and their databases, and never a ciphertext', async () => {
    const id = freshDevice()
    const vault = (await activateDevice(id))!
    await rememberDeviceSelf(self())
    expect(currentVault()).toBe(vault)

    keepAnswer(null, dashboard([DB]))
    const entries = [block('e-plain', { parentId: DB }), block('e-sealed', { parentId: DB, properties: { title: 'x', values: { pin: envelope } } } as Partial<Block>)]
    keepAnswer(await requestKey('gql:CollectionEntries', 'q', { collectionId: DB }), { collectionEntries: [entries[0]] }, [DB])
    keepAnswer(await requestKey('gql:CollectionEntries', 'q', { collectionId: DB, n: 2 }), { collectionEntries: entries }, [DB])
    // Out of scope: another database and what it holds.
    keepAnswer(await requestKey('gql:CollectionEntries', 'q', { collectionId: OTHER }), { collectionEntries: [block('e-other', { parentId: OTHER })] }, [OTHER])
    keepAnswer(null, block('stray'))
    await settle()

    const name = `devotion-device-${id}`
    const keys = await rawKeys(name, 'blocks')
    expect(keys.sort()).toEqual([DASH, 'e-plain'])
    expect(await rawKeys(name, 'queries')).toHaveLength(1)
    // Decrypted, nothing holds an envelope.
    const reopened = await openVault(`device-${id}`)
    const all = JSON.stringify([...(await reopened.list('blocks')), ...(await reopened.list('queries'))])
    expect(all).toContain('e-plain')
    expect(all).not.toContain('"ct"')
    expect(all).not.toContain('e-other')
    ;(reopened as { close?: () => void }).close?.()
  })

  it('keeps nothing of a database marked "never stored"', async () => {
    await activateDevice(freshDevice())
    await rememberDeviceSelf(self())
    keepAnswer(null, dashboard([DB]))
    noteBlocks([block(DB, { type: 'collection', properties: { offline: 'never' } } as Partial<Block>)])
    keepAnswer(await requestKey('gql:CollectionEntries', 'q', { collectionId: DB }), { collectionEntries: [block('e1', { parentId: DB })] }, [DB])
    await settle()
    const vault = currentVault()!
    expect((await vault.list('blocks')).map((b) => b.id)).toEqual([DASH])
    expect(await vault.list('queries')).toEqual([])
  })

  it('drops a database taken from the device, and its entries, from the raw database', async () => {
    const id = freshDevice()
    await activateDevice(id)
    await rememberDeviceSelf(self())
    keepAnswer(null, dashboard([DB]))
    keepAnswer(null, block('e1', { parentId: DB }))
    await settle()
    expect((await rawKeys(`devotion-device-${id}`, 'blocks')).sort()).toEqual([DASH, 'e1'])
    // Still on the dashboard's layout, but no longer allowed.
    await rememberDeviceSelf(self({ databases: [] }))
    expect(await rawKeys(`devotion-device-${id}`, 'blocks')).toEqual([DASH])
    await rememberDeviceSelf(self({ dashboards: [], databases: [] }))
    expect(await rawKeys(`devotion-device-${id}`, 'blocks')).toEqual([])
  })

  it('an older server listing no databases: the widgets\' databases stand in', async () => {
    await activateDevice(freshDevice())
    await rememberDeviceSelf(self({ databases: undefined }))
    keepAnswer(null, dashboard([DB]))
    keepAnswer(null, block('e1', { parentId: DB }))
    keepAnswer(null, block('e2', { parentId: OTHER }))
    await settle()
    expect((await currentVault()!.list('blocks')).map((b) => b.id).sort()).toEqual([DASH, 'e1'])
  })

  it('shows its dashboard from its own copy during a network cut, and knows itself after a restart', async () => {
    const id = freshDevice()
    setDeviceMode(true)
    await activateDevice(id)
    await rememberDeviceSelf(self())
    fetchMock.mockResolvedValueOnce(json(dashboard([DB])))
    const online = await getPage(DASH)
    expect(online.id).toBe(DASH)
    expect(servedFromVaultAt(DASH)).toBeNull()
    await settle()

    // Restart without network: the wall reopens its vault.
    deactivateDevice({ release: false })
    resetReadCacheForTests()
    await activateDevice(id)
    expect(deviceSelf()?.name).toBe('Kitchen wall')
    reportServerUnreachable()
    fetchMock.mockRejectedValue(new TypeError('Failed to fetch'))
    const offline = await getPage(DASH)
    expect(offline.properties.title).toBe('Kitchen')
    expect(servedFromVaultAt(DASH)).toEqual(expect.any(Number))
  })

  it('revoked: the whole vault goes', async () => {
    const id = freshDevice()
    await activateDevice(id)
    await rememberDeviceSelf(self({ allowedActions: ['create_entry'] }))
    keepAnswer(null, dashboard([DB]))
    await enqueueForDevice({ kind: 'createEntry', parent: DB, title: 'milk' }).catch(() => undefined)
    await settle()
    expect(await databaseNames()).toContain(`devotion-device-${id}`)

    await forgetDeviceVault(id)
    expect(await databaseNames()).not.toContain(`devotion-device-${id}`)
    expect(currentVault()).toBeNull()
    expect(deviceSelf()).toBeNull()
    expect(pendingOps()).toEqual([])
    expect(listKept()).toEqual([])
  })

  it('holds a signed-in account vault closed while the wall is on screen', async () => {
    const id = freshDevice()
    const wall = await activateDevice(id)
    await activateAccount('owner', async () => memoryVault())
    expect(currentVault()).toBe(wall)
    // The wall goes: the account asked for meanwhile opens.
    deactivateDevice()
    await vi.waitFor(() => expect((currentVault() as { userId?: string } | null)?.userId).toBe('owner'))
  })
})

describe('wall screen outbox', () => {
  it('queues only what the device may do; the rest is refused with a message', async () => {
    await activateDevice(freshDevice())
    await rememberDeviceSelf(self({ allowedActions: [] }))
    await expect(enqueueForDevice({ kind: 'createEntry', parent: DB, title: 'a' })).rejects.toMatchObject({
      code: 'DEVICE_OFFLINE_REFUSED',
    })
    await rememberDeviceSelf(self({ allowedActions: ['create_entry', 'update_entry'] }))
    await expect(enqueueForDevice({ kind: 'setTitle', target: 'e1', title: 'b' })).rejects.toMatchObject({
      code: 'DEVICE_OFFLINE_REFUSED',
    })
    await expect(enqueueForDevice({ kind: 'trash', target: 'e1' })).rejects.toMatchObject({
      code: 'DEVICE_OFFLINE_REFUSED',
    })
    // Offline: nothing is sent, the op waits.
    reportServerUnreachable()
    fetchMock.mockRejectedValue(new TypeError('Failed to fetch'))
    expect(await deviceCreateEntry(DB, { title: 'milk' })).toBe('queued')
    expect(pendingOps().map((o) => o.kind)).toContain('createEntry')
  })

  it('a READONLY_DEVICE answer becomes a kept version', async () => {
    setDeviceMode(true)
    await activateDevice(freshDevice())
    await rememberDeviceSelf(self({ allowedActions: ['create_entry'] }))
    fetchMock.mockResolvedValue(json({ error: { code: 'READONLY_DEVICE', message: 'ro' } }, 403))
    await enqueueForDevice({ kind: 'createEntry', parent: DB, title: 'milk' })
    await flush()
    await vi.waitFor(() => expect(listKept().map((k) => k.code)).toContain('READONLY_DEVICE'))
    expect(pendingOps()).toEqual([])
  })
})

describe('guest link', () => {
  it('stores nothing on the device', async () => {
    const vault: Vault = memoryVault()
    setCurrentVault(vault)
    setVaultReady(Promise.resolve(vault))
    const before = await databaseNames()
    registerGuestToken('share-token')
    fetchMock.mockResolvedValueOnce(json(block('g1')))
    expect((await getPage('g1')).id).toBe('g1')
    await settle()
    expect(await vault.list('blocks')).toEqual([])
    expect(await vault.list('queries')).toEqual([])
    expect(await databaseNames()).toEqual(before)
  })
})
