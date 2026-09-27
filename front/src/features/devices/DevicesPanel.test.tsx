import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  listDevices,
  registerDevice,
  revokeDevice,
  type Device,
} from '@/lib/api'
import { makeBlock } from '@/test-fixtures'
import { DevicesPanel } from './DevicesPanel'

vi.mock('@/lib/api', () => ({
  listDevices: vi.fn(),
  registerDevice: vi.fn(),
  renameDevice: vi.fn(),
  renewDevicePairing: vi.fn(),
  revokeDevice: vi.fn(),
  pairDevice: vi.fn(),
  unpairDevice: vi.fn().mockResolvedValue(undefined),
  getDeviceSelf: vi.fn().mockReturnValue(new Promise(() => {})),
  setDeviceMode: vi.fn(),
  tooManyAttemptsMessage: () => null,
  ApiError: class ApiError extends Error {
    code: string
    constructor(message: string, code = 'UNKNOWN_ERROR') {
      super(message)
      this.code = code
    }
  },
}))

vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: vi.fn() } }))

const wall: Device = {
  id: 'dev-1',
  name: 'Kitchen wall',
  kind: 'restricted',
  allowedDatabases: [],
  allowedDashboards: ['dash-1'],
  allowedActions: [],
  status: 'paired',
  pairingExpiresAt: null,
  lastSeenAt: new Date(Date.now() - 5 * 60000).toISOString(),
  createdAt: '2026-09-01T00:00:00Z',
}

const groceries = makeBlock('db-groceries', { type: 'collection', properties: { title: 'Groceries' } })
const finances = makeBlock('db-finances', { type: 'collection', properties: { title: 'Finances' } })
const kitchen = makeBlock('dash-1', {
  type: 'dashboard',
  properties: {
    title: 'Kitchen',
    layout: [
      { id: 'w1', type: 'list', dataSourceId: 'db-groceries', x: 0, y: 0, w: 1, h: 1, config: {} },
    ],
  },
})

describe('DevicesPanel', () => {
  beforeEach(() => {
    vi.mocked(listDevices).mockReset().mockResolvedValue([wall])
    vi.mocked(registerDevice).mockReset()
    vi.mocked(revokeDevice).mockReset().mockResolvedValue(undefined)
  })

  it('lists devices with their type and last activity', async () => {
    render(<DevicesPanel pages={[]} />)
    const row = (await screen.findByText('Kitchen wall')).closest('li') as HTMLElement
    expect(within(row).getByText(/Restricted · Last active 5 minutes ago/)).toBeInTheDocument()
  })

  it('revokes a device only after confirmation', async () => {
    render(<DevicesPanel pages={[]} />)
    const row = (await screen.findByText('Kitchen wall')).closest('li') as HTMLElement
    fireEvent.click(within(row).getByRole('button', { name: 'Revoke' }))
    expect(revokeDevice).not.toHaveBeenCalled()
    expect(screen.getByText(/loses all access immediately/i)).toBeInTheDocument()
    vi.mocked(listDevices).mockResolvedValue([])
    fireEvent.click(screen.getByRole('button', { name: 'Revoke' }))
    await waitFor(() => expect(revokeDevice).toHaveBeenCalledWith('dev-1'))
    expect(await screen.findByText('No devices yet.')).toBeInTheDocument()
  })

  it('keeps Revoke visible and puts Rename and New link in the row menu', async () => {
    vi.mocked(listDevices).mockResolvedValue([{ ...wall, status: 'pending' }])
    render(<DevicesPanel pages={[]} />)
    const row = (await screen.findByText('Kitchen wall')).closest('li') as HTMLElement
    expect(within(row).queryByRole('button', { name: 'Rename' })).toBeNull()
    expect(within(row).queryByRole('button', { name: 'New link' })).toBeNull()
    fireEvent.contextMenu(row)
    expect(await screen.findByRole('menuitem', { name: 'Rename' })).toBeInTheDocument()
    expect(screen.getByRole('menuitem', { name: 'New link' })).toBeInTheDocument()
  })

  it('a paired device offers no New link', async () => {
    render(<DevicesPanel pages={[]} />)
    const row = (await screen.findByText('Kitchen wall')).closest('li') as HTMLElement
    fireEvent.contextMenu(row)
    expect(await screen.findByRole('menuitem', { name: 'Rename' })).toBeInTheDocument()
    expect(screen.queryByRole('menuitem', { name: 'New link' })).toBeNull()
  })

  it('registers a wall display with the databases its dashboard reads, then shows the pairing link', async () => {
    vi.mocked(listDevices).mockResolvedValue([])
    vi.mocked(registerDevice).mockResolvedValue({
      device: { ...wall, status: 'pending' },
      pairingUrl: 'http://app.test/pair/secret-code',
      pairingExpiresAt: null,
    })
    render(<DevicesPanel pages={[groceries, finances, kitchen]} />)
    fireEvent.click(await screen.findByRole('button', { name: 'Add device' }))
    fireEvent.change(screen.getByPlaceholderText('Kitchen wall'), {
      target: { value: 'Kitchen wall' },
    })
    fireEvent.click(screen.getByRole('checkbox', { name: 'Kitchen' }))
    // The dashboard's list widget reads Groceries: allowed with it.
    expect(screen.getByRole('checkbox', { name: 'Groceries' })).toBeChecked()
    expect(screen.getByRole('checkbox', { name: 'Finances' })).not.toBeChecked()
    fireEvent.click(screen.getByRole('button', { name: 'Create pairing link' }))
    await waitFor(() =>
      expect(registerDevice).toHaveBeenCalledWith({
        name: 'Kitchen wall',
        kind: 'restricted',
        allowedDashboards: ['dash-1'],
        allowedDatabases: ['db-groceries'],
        allowedActions: [],
      }),
    )
    expect(await screen.findByLabelText('Pairing link')).toHaveValue(
      'http://app.test/pair/secret-code',
    )
  })

  it('does not offer to create a restricted device with nothing to show', async () => {
    vi.mocked(listDevices).mockResolvedValue([])
    render(<DevicesPanel pages={[kitchen]} />)
    fireEvent.click(await screen.findByRole('button', { name: 'Add device' }))
    fireEvent.change(screen.getByPlaceholderText('Kitchen wall'), { target: { value: 'Hall' } })
    expect(screen.getByRole('button', { name: 'Create pairing link' })).toBeDisabled()
  })
})
