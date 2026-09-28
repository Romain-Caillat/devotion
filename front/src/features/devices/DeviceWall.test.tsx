import 'fake-indexeddb/auto'
import { render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: vi.fn(), warning: vi.fn(), info: vi.fn() } }))

import { DeviceWall } from './DeviceSurface'
import { getPairedDevice, rememberPairedDevice } from '@/lib/pairedDevice'
import { resetStoreForTests } from '@/lib/offline/store'
import { resetVaultSessionForTests } from '@/lib/offline/vaultSession'
import { resetDeviceVaultForTests } from '@/lib/offline/deviceVault'
import { resetConnectivityForTests } from '@/lib/offline/connectivity'

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } })
}

const names = async () => (await indexedDB.databases()).map((d) => d.name)

let fetchMock: ReturnType<typeof vi.fn>

beforeEach(() => {
  resetStoreForTests()
  resetVaultSessionForTests()
  resetDeviceVaultForTests()
  resetConnectivityForTests()
  fetchMock = vi.fn()
  vi.stubGlobal('fetch', fetchMock)
})

afterEach(() => {
  localStorage.removeItem('devotion.pairedDevice')
  vi.unstubAllGlobals()
})

describe('DeviceWall', () => {
  it('opens its own vault, then shows the wall', async () => {
    rememberPairedDevice({ id: 'wall-ok', name: 'Kitchen wall' })
    fetchMock.mockImplementation(async () =>
      json({ data: { id: 'wall-ok', name: 'Kitchen wall', allowedActions: ['create_entry'], dashboards: [] } }),
    )
    render(
      <MemoryRouter>
        <DeviceWall wall={(readOnly) => <p>{readOnly ? 'wall read-only' : 'wall can add'}</p>} />
      </MemoryRouter>,
    )
    expect(await screen.findByText('wall can add')).toBeInTheDocument()
    expect(await names()).toContain('devotion-device-wall-ok')
  })

  it('revoked: wipes its vault, forgets the pairing, goes blank', async () => {
    rememberPairedDevice({ id: 'wall-revoked', name: 'Kitchen wall' })
    fetchMock.mockImplementation(async (url: string) =>
      String(url).includes('/devices/unpair')
        ? new Response(null, { status: 204 })
        : json({ error: { code: 'INVALID_DEVICE_TOKEN', message: 'no' } }, 401),
    )
    render(
      <MemoryRouter>
        <DeviceWall wall={() => <p>wall</p>} />
      </MemoryRouter>,
    )
    expect(await screen.findByText(/no longer connected|plus connecté/)).toBeInTheDocument()
    await waitFor(async () => expect(await names()).not.toContain('devotion-device-wall-revoked'))
    await waitFor(() => expect(getPairedDevice()).toBeNull())
    expect(screen.queryByText('wall')).not.toBeInTheDocument()
  })
})
