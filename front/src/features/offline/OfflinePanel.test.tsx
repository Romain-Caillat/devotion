import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Block } from '@/lib/types'
import { registerPurgeHandler, resetPoliciesForTests } from '@/lib/offline/policy'
import { resetSyncStatusForTests, setLastSynced } from '@/lib/offline/syncStatus'
import { OfflinePanel } from './OfflinePanel'

vi.mock('@/lib/api', () => ({ setOfflinePolicy: vi.fn() }))
const net = vi.hoisted(() => ({ offline: false }))
vi.mock('./useOffline', () => ({ useIsOffline: () => net.offline }))

import { setOfflinePolicy } from '@/lib/api'

function block(id: string, type: Block['type'], title: string, offline?: string): Block {
  return {
    id,
    type,
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title, ...(offline ? { offline } : {}) },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-09-28T00:00:00Z',
    updatedAt: '2026-09-28T00:00:00Z',
  }
}

const pages = [
  block('db-1', 'collection', 'Tasks'),
  block('p-1', 'page', 'Notes'),
  block('db-2', 'collection', 'Bills', 'never'),
]

function stubEstimate(estimate: (() => Promise<StorageEstimate>) | undefined) {
  Object.defineProperty(navigator, 'storage', {
    configurable: true,
    value: estimate ? { estimate } : undefined,
  })
}

describe('OfflinePanel (platform/work-offline)', () => {
  beforeEach(() => {
    resetPoliciesForTests()
    net.offline = false
    vi.mocked(setOfflinePolicy).mockReset()
    stubEstimate(async () => ({ usage: 12_300_000, quota: 1e9 }))
  })
  afterEach(() => stubEstimate(undefined))

  it('lists every database with its policy, visited by default', async () => {
    render(<OfflinePanel pages={pages} />)
    const list = screen.getByRole('list', { name: 'Databases and what they keep on this device' })
    expect(within(list).getAllByRole('listitem')).toHaveLength(2)
    expect(screen.queryByText('Notes')).toBeNull()
    expect(screen.getByRole('combobox', { name: 'Offline: Tasks' })).toHaveValue('visited')
    expect(screen.getByRole('combobox', { name: 'Offline: Bills' })).toHaveValue('never')
  })

  it('changes a policy from here', async () => {
    vi.mocked(setOfflinePolicy).mockResolvedValue(block('db-1', 'collection', 'Tasks', 'always'))
    render(<OfflinePanel pages={pages} />)
    const select = screen.getByRole('combobox', { name: 'Offline: Tasks' })
    fireEvent.change(select, { target: { value: 'always' } })
    await waitFor(() => expect(select).toHaveValue('always'))
    expect(setOfflinePolicy).toHaveBeenCalledWith('db-1', 'always')
  })

  it('cannot change a policy offline', () => {
    net.offline = true
    render(<OfflinePanel pages={pages} />)
    expect(screen.getByRole('combobox', { name: 'Offline: Tasks' })).toBeDisabled()
  })

  it('shows the space used on this device, in the locale format', async () => {
    render(<OfflinePanel pages={pages} />)
    expect(await screen.findByText('Space used on this device: 12.3 MB')).toBeInTheDocument()
  })

  it('says the space is unknown when the browser cannot tell', async () => {
    stubEstimate(undefined)
    render(<OfflinePanel pages={pages} />)
    expect(await screen.findByText('Space used on this device: unknown')).toBeInTheDocument()
  })

  it('clears the kept data through the registered handler', async () => {
    const purge = vi.fn(async () => {})
    registerPurgeHandler(purge)
    render(<OfflinePanel pages={pages} />)
    fireEvent.click(screen.getByRole('button', { name: 'Clear data kept on this device' }))
    await waitFor(() => expect(purge).toHaveBeenCalledTimes(1))
  })

  it('says when each kept database last caught up here', () => {
    resetSyncStatusForTests()
    setLastSynced('db-1', Date.now() - 5 * 60_000)
    render(<OfflinePanel pages={pages} />)
    const rows = screen.getAllByRole('listitem')
    expect(within(rows[0]).getByText('Synced 5 minutes ago')).toBeInTheDocument()
    // "Never stored": nothing to catch up with.
    expect(within(rows[1]).queryByTestId('offline-synced')).toBeNull()
    resetSyncStatusForTests()
  })

  it('says a database was not synced here yet', () => {
    resetSyncStatusForTests()
    render(<OfflinePanel pages={pages} />)
    expect(screen.getByText('Not synced on this device yet')).toBeInTheDocument()
  })
})
