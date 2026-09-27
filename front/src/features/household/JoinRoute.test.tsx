import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'

const api = vi.hoisted(() => ({
  beginJoinRequest: vi.fn(),
  finishJoinRequest: vi.fn(),
  collectJoinRequest: vi.fn(),
}))
vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return { ApiError: actual.ApiError, tooManyAttemptsMessage: actual.tooManyAttemptsMessage, ...api }
})

const createPasskey = vi.fn()
vi.mock('@/lib/webauthn', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/webauthn')>()
  return { ...actual, passkeysSupported: () => true, createPasskey: (...a: unknown[]) => createPasskey(...a) }
})

const adoptSession = vi.fn()
vi.mock('@/lib/auth', () => ({ useAuth: () => ({ adoptSession }) }))

import { ApiError } from '@/lib/api'
import { JoinRoute, JOIN_COLLECT_INTERVAL_MS } from './JoinRoute'

function renderJoin(code = 'abc') {
  return render(
    <MemoryRouter initialEntries={[`/join?code=${code}`]}>
      <Routes>
        <Route path="/join" element={<JoinRoute />} />
        <Route path="/" element={<p>home</p>} />
      </Routes>
    </MemoryRouter>,
  )
}

const session = {
  user: { id: 'bob', email: 'bob@home.test' },
  access_token: 'a',
  refresh_token: 'r',
  access_expires_at: '2026-09-27T12:00:00Z',
}

beforeEach(() => {
  for (const m of [...Object.values(api), createPasskey, adoptSession]) m.mockReset()
  sessionStorage.clear()
  api.beginJoinRequest.mockResolvedValue({ name: 'Bob', email: 'bob@home.test', ceremonyId: 'c1', options: { publicKey: {} } })
  createPasskey.mockResolvedValue({ id: 'new' })
  api.finishJoinRequest.mockResolvedValue({
    secret: 's3cret',
    matchNumber: 4821,
    expiresAt: new Date(Date.now() + 86_400_000).toISOString(),
  })
})

afterEach(() => vi.useRealTimers())

describe('JoinRoute (access/manage-household)', () => {
  it('registers the passkey, shows the number, and lands signed in once approved', async () => {
    api.collectJoinRequest
      .mockResolvedValueOnce({ status: 'pending' })
      .mockResolvedValueOnce({ status: 'approved', kind: 'trusted', ...session })
    vi.useFakeTimers({ shouldAdvanceTime: true })
    renderJoin()
    fireEvent.click(screen.getByRole('button', { name: 'Create my passkey' }))
    expect(await screen.findByText('4821')).toBeInTheDocument()
    expect(api.beginJoinRequest).toHaveBeenCalledWith('abc')
    expect(api.finishJoinRequest).toHaveBeenCalledWith('c1', { id: 'new' })

    await act(() => vi.advanceTimersByTimeAsync(JOIN_COLLECT_INTERVAL_MS * 2))
    expect(api.collectJoinRequest).toHaveBeenCalledWith('s3cret')
    await waitFor(() => expect(screen.getByText('home')).toBeInTheDocument())
    expect(adoptSession).toHaveBeenCalledWith(expect.objectContaining({ access_token: 'a' }))
  })

  it('finds the wait again after a reload, since the link is already spent', async () => {
    api.collectJoinRequest.mockResolvedValue({ status: 'pending' })
    const first = renderJoin()
    fireEvent.click(screen.getByRole('button', { name: 'Create my passkey' }))
    expect(await screen.findByText('4821')).toBeInTheDocument()
    first.unmount()
    renderJoin()
    expect(screen.getByText('4821')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Create my passkey' })).toBeNull()
  })

  it('explains a link that no longer works', async () => {
    api.beginJoinRequest.mockRejectedValue(new ApiError('x', 'INVALID_INVITATION', undefined, 401))
    renderJoin()
    fireEvent.click(screen.getByRole('button', { name: 'Create my passkey' }))
    expect(await screen.findByRole('alert')).toHaveTextContent(/no longer works/)
    expect(createPasskey).not.toHaveBeenCalled()
  })
})
