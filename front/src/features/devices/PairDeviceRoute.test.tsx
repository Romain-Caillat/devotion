import { render, screen } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { pairDevice } from '@/lib/api'
import { PairDeviceRoute } from './DeviceSurface'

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

describe('PairDeviceRoute', () => {
  afterEach(() => localStorage.removeItem('devotion.pairedDevice'))

  function renderPair() {
    return render(
      <MemoryRouter initialEntries={['/pair/the-code']}>
        <Routes>
          <Route path="/pair/:code" element={<PairDeviceRoute />} />
          <Route path="/device" element={<p>device home</p>} />
        </Routes>
      </MemoryRouter>,
    )
  }

  it('turns this browser into the paired wall display', async () => {
    vi.mocked(pairDevice).mockResolvedValue({
      kind: 'restricted',
      deviceId: 'dev-1',
      name: 'Kitchen wall',
    })
    renderPair()
    expect(await screen.findByText('device home')).toBeInTheDocument()
    expect(pairDevice).toHaveBeenCalledTimes(1)
    expect(JSON.parse(localStorage.getItem('devotion.pairedDevice') ?? 'null')).toEqual({
      id: 'dev-1',
      name: 'Kitchen wall',
    })
  })

  it('explains a used or expired link', async () => {
    const { ApiError } = await import('@/lib/api')
    vi.mocked(pairDevice).mockRejectedValue(new ApiError('no', 'INVALID_PAIRING_CODE'))
    renderPair()
    expect(await screen.findByText(/expired or was already used/i)).toBeInTheDocument()
    expect(localStorage.getItem('devotion.pairedDevice')).toBeNull()
  })
})
