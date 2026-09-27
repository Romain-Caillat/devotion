import { beforeEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'

const api = vi.hoisted(() => ({
  listHouseholdAccounts: vi.fn(),
  listHouseholdInvitations: vi.fn(),
  inviteHouseholdMember: vi.fn(),
  withdrawHouseholdInvitation: vi.fn(),
  removeHouseholdAccount: vi.fn(),
  approveHouseholdInvitation: vi.fn(),
  denyHouseholdInvitation: vi.fn(),
  stepUpOptions: vi.fn(),
}))
vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return { ApiError: actual.ApiError, tooManyAttemptsMessage: actual.tooManyAttemptsMessage, ...api }
})

const getPasskey = vi.fn()
vi.mock('@/lib/webauthn', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/webauthn')>()
  return { ...actual, getPasskey: (...a: unknown[]) => getPasskey(...a) }
})

const me = vi.hoisted(() => ({ id: 'admin' }))
vi.mock('@/lib/auth', () => ({ useAuth: () => ({ user: { id: me.id, email: 'x' } }) }))

const toastError = vi.fn()
vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: (m: string) => toastError(m) } }))

import { ApiError } from '@/lib/api'
import { HouseholdPanel } from './HouseholdPanel'

const admin = { id: 'admin', name: null, email: 'owner@home.test', isAdmin: true, joinedAt: '2026-01-01T10:00:00Z' }
const alice = { id: 'alice', name: 'Alice', email: 'alice@home.test', isAdmin: false, joinedAt: '2026-09-01T10:00:00Z' }
const request = {
  id: 'inv1',
  name: 'Bob',
  email: 'bob@home.test',
  state: 'requested' as const,
  createdAt: '2026-09-26T10:00:00Z',
  codeExpiresAt: '2026-10-03T10:00:00Z',
  description: 'Safari on iPhone',
  requestedAt: '2026-09-27T10:00:00Z',
  requestExpiresAt: '2026-09-28T10:00:00Z',
}

beforeEach(() => {
  for (const m of [...Object.values(api), getPasskey, toastError]) m.mockReset()
  me.id = 'admin'
  api.listHouseholdAccounts.mockResolvedValue([admin, alice])
  api.listHouseholdInvitations.mockResolvedValue([])
  api.stepUpOptions.mockResolvedValue({ ceremonyId: 'su', options: { publicKey: {} } })
  getPasskey.mockResolvedValue({ id: 'cred' })
})

async function openApproval() {
  api.listHouseholdInvitations.mockResolvedValue([request])
  render(<HouseholdPanel />)
  fireEvent.click(await screen.findByRole('button', { name: 'Approve' }))
  const dialog = await screen.findByTestId('approve-member-dialog')
  return dialog
}

function typeNumber(dialog: HTMLElement, value: string) {
  fireEvent.change(within(dialog).getByPlaceholderText('0000'), { target: { value } })
  fireEvent.click(within(dialog).getByRole('button', { name: 'Approve with a passkey' }))
}

describe('HouseholdPanel (access/manage-household)', () => {
  it('approves a join request with the typed number and a passkey check', async () => {
    api.approveHouseholdInvitation.mockResolvedValue({ ...alice, id: 'bob' })
    const dialog = await openApproval()
    typeNumber(dialog, '4821')
    await waitFor(() =>
      expect(api.approveHouseholdInvitation).toHaveBeenCalledWith('inv1', { ceremonyId: 'su', credential: { id: 'cred' } }),
    )
    expect(api.stepUpOptions).toHaveBeenCalledWith('approve_member', 'inv1', 4821)
    await waitFor(() => expect(screen.queryByTestId('approve-member-dialog')).toBeNull())
  })

  it('clears a wrong number and keeps the dialog open to type it again', async () => {
    api.stepUpOptions.mockRejectedValue(new ApiError('x', 'WRONG_APPROVAL_NUMBER', undefined, 403))
    const dialog = await openApproval()
    typeNumber(dialog, '1111')
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/not the number/)
    expect(within(dialog).getByPlaceholderText('0000')).toHaveValue('')
    expect(api.approveHouseholdInvitation).not.toHaveBeenCalled()
  })

  it('closes the dialog after the third wrong number', async () => {
    api.stepUpOptions.mockRejectedValue(new ApiError('x', 'APPROVAL_NUMBER_EXHAUSTED', undefined, 403))
    const dialog = await openApproval()
    typeNumber(dialog, '1111')
    await waitFor(() => expect(screen.queryByTestId('approve-member-dialog')).toBeNull())
    expect(toastError).toHaveBeenCalledWith(expect.stringMatching(/Three wrong numbers/))
  })

  it('shows a non-administrator the members only, with nothing to change', async () => {
    me.id = 'alice'
    render(<HouseholdPanel />)
    expect(await screen.findByText('Alice (you)')).toBeInTheDocument()
    expect(screen.getByText('owner@home.test')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Add a person' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Remove' })).toBeNull()
    expect(api.listHouseholdInvitations).not.toHaveBeenCalled()
  })

  it('removes a member only after a confirmation that says what moves to the admin', async () => {
    api.removeHouseholdAccount.mockResolvedValue(undefined)
    render(<HouseholdPanel />)
    const row = (await screen.findByText('Alice')).closest('li') as HTMLElement
    // Never on the administrator's own row.
    expect(screen.getAllByRole('button', { name: 'Remove' })).toHaveLength(1)
    fireEvent.click(within(row).getByRole('button', { name: 'Remove' }))
    expect(await screen.findByText(/pages and databases come to you/)).toBeInTheDocument()
    expect(api.removeHouseholdAccount).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole('button', { name: 'Remove from household' }))
    await waitFor(() => expect(api.removeHouseholdAccount).toHaveBeenCalledWith('alice'))
  })

  it('keeps Remove visible on a member row and offers it in the row menu, never on your own row', async () => {
    render(<HouseholdPanel />)
    const row = (await screen.findByText('Alice')).closest('li') as HTMLElement
    expect(within(row).getByRole('button', { name: 'Remove' })).toBeInTheDocument()
    fireEvent.contextMenu(row)
    expect(await screen.findByRole('menuitem', { name: 'Copy email' })).toBeInTheDocument()
    expect(screen.getByRole('menuitem', { name: 'Remove' })).toBeInTheDocument()
    fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' })
    await waitFor(() => expect(screen.queryByRole('menuitem', { name: 'Copy email' })).toBeNull())

    const own = screen.getByText('owner@home.test (you)').closest('li') as HTMLElement
    fireEvent.contextMenu(own)
    expect(await screen.findByRole('menuitem', { name: 'Copy email' })).toBeInTheDocument()
    expect(screen.queryByRole('menuitem', { name: 'Remove' })).toBeNull()
  })

  it('gives the invitation link once the person is added', async () => {
    api.inviteHouseholdMember.mockResolvedValue({
      invitation: { ...request, state: 'invited', name: 'Carol' },
      joinUrl: 'https://home.test/join?code=abc',
    })
    render(<HouseholdPanel />)
    fireEvent.click(await screen.findByRole('button', { name: 'Add a person' }))
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: ' Carol ' } })
    fireEvent.change(screen.getByLabelText('Email'), { target: { value: 'carol@home.test' } })
    fireEvent.click(screen.getByRole('button', { name: 'Create the invitation link' }))
    const link = await screen.findByTestId('household-join-link')
    expect(api.inviteHouseholdMember).toHaveBeenCalledWith('Carol', 'carol@home.test')
    expect(within(link).getByDisplayValue('https://home.test/join?code=abc')).toBeInTheDocument()
  })
})
