import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Block } from '@/lib/types'
import { getPolicy, rememberCollections, resetPoliciesForTests } from '@/lib/offline/policy'
import { DatabaseMenu } from './DatabaseMenu'

vi.mock('@/lib/api', () => ({ setOfflinePolicy: vi.fn(), updateBlock: vi.fn() }))
const net = vi.hoisted(() => ({ offline: false }))
vi.mock('@/features/offline/useOffline', () => ({ useIsOffline: () => net.offline }))

import { setOfflinePolicy, updateBlock } from '@/lib/api'

function collection(offline?: string): Block {
  return {
    id: 'db-1',
    type: 'collection',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: 'Tasks', ...(offline ? { offline } : {}) },
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-09-28T00:00:00Z',
    updatedAt: '2026-09-28T00:00:00Z',
  }
}

function openMenu() {
  fireEvent.click(screen.getByRole('button', { name: 'Database options' }))
}

describe('DatabaseMenu (platform/work-offline)', () => {
  beforeEach(() => {
    resetPoliciesForTests()
    net.offline = false
    vi.mocked(setOfflinePolicy).mockReset()
  })
  afterEach(() => {
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__
  })

  it('checks "Kept when visited" for a database that never chose', async () => {
    const db = collection()
    rememberCollections([db])
    render(<DatabaseMenu collection={db} onCollectionUpdated={() => {}} />)
    openMenu()
    const visited = await screen.findByRole('menuitemradio', { name: /Kept when visited/ })
    expect(visited).toHaveAttribute('aria-checked', 'true')
    expect(screen.getByRole('menuitemradio', { name: /Always available offline/ })).toHaveAttribute(
      'aria-checked',
      'false',
    )
  })

  it('saves the chosen policy and hands back the updated database', async () => {
    const db = collection()
    rememberCollections([db])
    vi.mocked(setOfflinePolicy).mockResolvedValue(collection('never'))
    const onUpdated = vi.fn()
    render(<DatabaseMenu collection={db} onCollectionUpdated={onUpdated} />)
    openMenu()
    fireEvent.click(await screen.findByRole('menuitemradio', { name: /Never stored on the device/ }))
    await waitFor(() => expect(onUpdated).toHaveBeenCalled())
    expect(setOfflinePolicy).toHaveBeenCalledWith('db-1', 'never')
    expect(getPolicy('db-1')).toBe('never')
  })

  it('says in the browser that the local copy has no device protection, not in the app', async () => {
    const db = collection()
    const { unmount } = render(<DatabaseMenu collection={db} onCollectionUpdated={() => {}} />)
    openMenu()
    expect(await screen.findByText(/local copy has no device protection/)).toBeInTheDocument()
    unmount()
    ;(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {}
    render(<DatabaseMenu collection={db} onCollectionUpdated={() => {}} />)
    openMenu()
    await screen.findByRole('menuitemradio', { name: /Always available offline/ })
    expect(screen.queryByText(/local copy has no device protection/)).toBeNull()
  })

  it('cannot change the policy offline', async () => {
    net.offline = true
    const db = collection()
    render(<DatabaseMenu collection={db} onCollectionUpdated={() => {}} />)
    openMenu()
    const never = await screen.findByRole('menuitemradio', { name: /Never stored on the device/ })
    expect(never).toHaveAttribute('aria-disabled', 'true')
    fireEvent.click(never)
    expect(setOfflinePolicy).not.toHaveBeenCalled()
    expect(screen.getByText('Changing this setting needs the network.')).toBeInTheDocument()
  })
})

describe('DatabaseMenu (calendar-server/enrich-calendar-events)', () => {
  beforeEach(() => {
    net.offline = false
    vi.mocked(updateBlock).mockReset()
  })

  it('shows nothing about calendars without a date column', () => {
    render(<DatabaseMenu collection={collection()} onCollectionUpdated={() => {}} />)
    openMenu()
    expect(screen.queryByText('Phone calendar')).not.toBeInTheDocument()
  })

  it('sets the alert of a dated database, keeping the place', async () => {
    const db = collection()
    db.properties = {
      ...db.properties,
      schema: [
        { name: 'When', type: 'date' },
        { name: 'Place', type: 'text' },
      ],
      calendarEvent: { location: 'Place' },
    }
    const saved = { ...db }
    vi.mocked(updateBlock).mockResolvedValue(saved)
    const onUpdated = vi.fn()
    render(<DatabaseMenu collection={db} onCollectionUpdated={onUpdated} />)
    openMenu()
    expect(await screen.findByText('Phone calendar')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('menuitemradio', { name: '30 minutes before' }))
    await waitFor(() =>
      expect(updateBlock).toHaveBeenCalledWith('db-1', {
        calendarEvent: { location: 'Place', alarmMinutes: 30 },
      }),
    )
    await waitFor(() => expect(onUpdated).toHaveBeenCalledWith(saved))
  })
})
