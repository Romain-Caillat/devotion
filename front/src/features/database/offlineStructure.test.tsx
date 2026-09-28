import { render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { MemoryRouter, Route, Routes } from 'react-router'
import type { Block } from '@/lib/types'
import { DatabaseView } from './DatabaseView'

vi.mock('@/lib/api', () => ({
  ApiError: class ApiError extends Error {},
  addProperty: vi.fn(),
  createEntry: vi.fn(),
  updateEntryValues: vi.fn(),
  listFilteredCollectionEntries: vi.fn(async () => []),
  getCollectionViews: vi.fn(),
  setActiveView: vi.fn(),
  getBlockGql: vi.fn(),
  updateViewConfig: vi.fn(),
  setOfflinePolicy: vi.fn(),
  getEffectiveRoleOnBlock: vi.fn().mockResolvedValue('editor'),
  listPermissionsByObjectGql: vi.fn().mockResolvedValue([]),
  listUsers: vi.fn().mockResolvedValue([]),
}))
vi.mock('@/lib/useBlockChangeSubscription', () => ({ useBlockChangeSubscription: vi.fn() }))
const net = vi.hoisted(() => ({ offline: false }))
vi.mock('@/features/offline/useOffline', () => ({ useIsOffline: () => net.offline }))

import { getBlockGql, getCollectionViews } from '@/lib/api'

const REASON = "Changing a database's structure needs the network"

function block(type: Block['type'], id: string, properties: Record<string, unknown>): Block {
  return {
    id,
    type,
    parentId: type === 'collection' ? null : 'db-1',
    sortOrder: 0,
    version: 1,
    properties,
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-09-28T00:00:00Z',
    updatedAt: '2026-09-28T00:00:00Z',
  }
}

function renderDatabase() {
  vi.mocked(getBlockGql).mockResolvedValue(
    block('collection', 'db-1', {
      title: 'Tasks',
      schema: [
        { name: 'Title', type: 'text' },
        { name: 'Due', type: 'date' },
      ],
    }),
  )
  vi.mocked(getCollectionViews).mockResolvedValue([block('collection-view', 'view-1', { viewType: 'table' })])
  return render(
    <MemoryRouter initialEntries={['/database/db-1']}>
      <Routes>
        <Route path="/database/:id" element={<DatabaseView />} />
      </Routes>
    </MemoryRouter>,
  )
}

describe('structure controls offline (platform/work-offline)', () => {
  beforeEach(() => {
    net.offline = false
  })

  it('are live online', async () => {
    renderDatabase()
    const add = await screen.findByRole('button', { name: 'Add property' })
    expect(add).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Add a view' })).toBeEnabled()
    expect(screen.getByRole('toolbar', { name: 'Database view controls' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Database options' })).toBeInTheDocument()
  })

  it('stay on screen, disabled, with the reason as tooltip', async () => {
    net.offline = true
    renderDatabase()
    const add = await screen.findByRole('button', { name: 'Add property' })
    expect(add).toBeDisabled()
    expect(add.closest('[title]')).toHaveAttribute('title', REASON)

    const addView = screen.getByRole('button', { name: 'Add a view' })
    expect(addView).toBeDisabled()
    expect(addView.closest('[title]')).toHaveAttribute('title', REASON)

    const toolbar = screen.getByRole('toolbar')
    expect(toolbar).toHaveAttribute('aria-disabled', 'true')
    expect(toolbar).toHaveAttribute('title', REASON)

    // Column headers keep their name but open nothing.
    await waitFor(() => expect(screen.getByRole('button', { name: /Edit property Due/ })).toBeDisabled())
  })
})
