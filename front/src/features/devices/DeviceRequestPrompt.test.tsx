import { describe, it, expect, vi, beforeEach } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'

const listDeviceRequests = vi.fn()
const approveDeviceRequest = vi.fn()
const denyDeviceRequest = vi.fn()
const stepUpOptions = vi.fn()
vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return {
    ApiError: actual.ApiError,
    tooManyAttemptsMessage: actual.tooManyAttemptsMessage,
    listDeviceRequests: (...a: unknown[]) => listDeviceRequests(...a),
    approveDeviceRequest: (...a: unknown[]) => approveDeviceRequest(...a),
    denyDeviceRequest: (...a: unknown[]) => denyDeviceRequest(...a),
    stepUpOptions: (...a: unknown[]) => stepUpOptions(...a),
  }
})

const getPasskey = vi.fn()
vi.mock('@/lib/webauthn', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/webauthn')>()
  return { ...actual, getPasskey: (...a: unknown[]) => getPasskey(...a) }
})

import { ApiError } from '@/lib/api'
import type { Block } from '@/lib/types'
import { DeviceRequestPrompt } from './DeviceRequestPrompt'

const request = {
  id: 'r1',
  description: 'Safari on iPhone',
  createdAt: new Date().toISOString(),
  expiresAt: new Date(Date.now() + 5 * 60_000).toISOString(),
}

const pages = [
  { id: 'db1', type: 'collection', parent_id: null, properties: { title: 'Groceries' } },
] as unknown as Block[]

beforeEach(() => {
  for (const m of [listDeviceRequests, approveDeviceRequest, denyDeviceRequest, stepUpOptions, getPasskey, toastError]) {
    m.mockReset()
  }
  listDeviceRequests.mockResolvedValue([request])
  stepUpOptions.mockResolvedValue({ ceremonyId: 'c', options: { publicKey: {} } })
  getPasskey.mockResolvedValue({ id: 'cred' })
  approveDeviceRequest.mockResolvedValue(undefined)
  denyDeviceRequest.mockResolvedValue(undefined)
})

const approveButton = () => screen.getByRole('button', { name: /approve with a passkey/i })
const numberField = () => screen.getByLabelText(/number shown on the new device/i)
const typeNumber = (value: string) => fireEvent.change(numberField(), { target: { value } })
const toastError = vi.fn()
vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: (...a: unknown[]) => toastError(...a) } }))

describe('DeviceRequestPrompt (access/sign-in-without-password)', () => {
  it('asks for the number shown on the new device and an explicit type before approving', async () => {
    render(<DeviceRequestPrompt pages={pages} />)
    expect(await screen.findByText(/safari on iphone is asking/i)).toBeInTheDocument()
    fireEvent.click(screen.getByLabelText(/^trusted/i))
    expect(approveButton()).toBeDisabled()
    typeNumber('48')
    expect(approveButton()).toBeDisabled()
    typeNumber('4821')
    expect(approveButton()).toBeEnabled()
  })

  it('approves as trusted after a fresh passkey check bound to this request', async () => {
    render(<DeviceRequestPrompt pages={pages} />)
    await screen.findByText(/safari on iphone is asking/i)
    typeNumber('4821')
    fireEvent.click(screen.getByLabelText(/^trusted/i))
    fireEvent.click(approveButton())
    await waitFor(() => expect(approveDeviceRequest).toHaveBeenCalled())
    expect(stepUpOptions).toHaveBeenCalledWith('approve', 'r1', 4821)
    expect(approveDeviceRequest).toHaveBeenCalledWith('r1', {
      stepUp: { ceremonyId: 'c', credential: { id: 'cred' } },
      name: 'Safari on iPhone',
      kind: 'trusted',
    })
  })

  it('a restricted device must be given something to see', async () => {
    render(<DeviceRequestPrompt pages={pages} />)
    await screen.findByText(/safari on iphone is asking/i)
    typeNumber('4821')
    fireEvent.click(screen.getByLabelText(/^restricted/i))
    expect(approveButton()).toBeDisabled()
    fireEvent.click(screen.getByLabelText('Groceries'))
    fireEvent.click(approveButton())
    await waitFor(() => expect(approveDeviceRequest).toHaveBeenCalled())
    expect(approveDeviceRequest.mock.calls[0][1]).toMatchObject({
      kind: 'restricted',
      allowedDatabases: ['db1'],
      allowedDashboards: [],
      allowedActions: [],
    })
  })

  it('a failed passkey check approves nothing and says so', async () => {
    approveDeviceRequest.mockRejectedValue(new ApiError('Insufficient role.', 'STEP_UP_FAILED', undefined, 403))
    render(<DeviceRequestPrompt pages={pages} />)
    await screen.findByText(/safari on iphone is asking/i)
    typeNumber('4821')
    fireEvent.click(screen.getByLabelText(/^trusted/i))
    fireEvent.click(approveButton())
    expect(await screen.findByRole('alert')).toHaveTextContent(/did not pass/i)
    expect(screen.getByTestId('device-request-prompt')).toBeInTheDocument()
  })

  it('declining needs no passkey and closes the prompt', async () => {
    render(<DeviceRequestPrompt pages={pages} />)
    await screen.findByText(/safari on iphone is asking/i)
    typeNumber('4821')
    listDeviceRequests.mockResolvedValue([])
    fireEvent.click(screen.getByRole('button', { name: /decline/i }))
    await waitFor(() => expect(denyDeviceRequest).toHaveBeenCalledWith('r1'))
    expect(stepUpOptions).not.toHaveBeenCalled()
    await waitFor(() => expect(screen.queryByTestId('device-request-prompt')).not.toBeInTheDocument())
  })

  it('a wrong number never reaches the passkey and can be typed again', async () => {
    stepUpOptions.mockRejectedValueOnce(new ApiError('Forbidden.', 'WRONG_APPROVAL_NUMBER', undefined, 403))
    render(<DeviceRequestPrompt pages={pages} />)
    await screen.findByText(/safari on iphone is asking/i)
    typeNumber('1234')
    fireEvent.click(screen.getByLabelText(/^trusted/i))
    fireEvent.click(approveButton())
    expect(await screen.findByRole('alert')).toHaveTextContent(/not the number shown/i)
    expect(getPasskey).not.toHaveBeenCalled()
    expect(approveDeviceRequest).not.toHaveBeenCalled()
    expect(numberField()).toHaveValue('')
    typeNumber('4821')
    fireEvent.click(approveButton())
    await waitFor(() => expect(approveDeviceRequest).toHaveBeenCalled())
    expect(stepUpOptions).toHaveBeenLastCalledWith('approve', 'r1', 4821)
  })

  it('the last wrong number closes the prompt and says why', async () => {
    stepUpOptions.mockRejectedValue(new ApiError('Forbidden.', 'APPROVAL_NUMBER_EXHAUSTED', undefined, 403))
    render(<DeviceRequestPrompt pages={pages} />)
    await screen.findByText(/safari on iphone is asking/i)
    listDeviceRequests.mockResolvedValue([])
    typeNumber('1234')
    fireEvent.click(screen.getByLabelText(/^trusted/i))
    fireEvent.click(approveButton())
    await waitFor(() => expect(screen.queryByTestId('device-request-prompt')).not.toBeInTheDocument())
    expect(toastError).toHaveBeenCalledWith(expect.stringMatching(/three wrong numbers/i))
    expect(getPasskey).not.toHaveBeenCalled()
  })

  it('an expired request is never offered', async () => {
    listDeviceRequests.mockResolvedValue([{ ...request, expiresAt: new Date(Date.now() - 1000).toISOString() }])
    render(<DeviceRequestPrompt pages={pages} />)
    await waitFor(() => expect(listDeviceRequests).toHaveBeenCalled())
    expect(screen.queryByTestId('device-request-prompt')).not.toBeInTheDocument()
  })
})
