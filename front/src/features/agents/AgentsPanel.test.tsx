import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createAgentToken, listAgentTokens, revokeAgentToken } from '@/lib/api'
import { AgentsPanel } from './AgentsPanel'

vi.mock('@/lib/api', async (importOriginal) => ({
  ...(({ ApiError, tooManyAttemptsMessage }) => ({ ApiError, tooManyAttemptsMessage }))(
    await importOriginal<typeof import('@/lib/api')>(),
  ),
  listAgentTokens: vi.fn(),
  createAgentToken: vi.fn(),
  revokeAgentToken: vi.fn(),
}))

vi.mock('sonner', () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}))

describe('AgentsPanel', () => {
  beforeEach(() => {
    vi.mocked(listAgentTokens).mockReset()
    vi.mocked(createAgentToken).mockReset()
    vi.mocked(revokeAgentToken).mockReset()
  })

  it('shows a new token once, with the command that registers it', async () => {
    vi.mocked(listAgentTokens).mockResolvedValue([])
    vi.mocked(createAgentToken).mockResolvedValue({
      id: 'a1',
      name: 'Claude Code',
      expiresAt: '2027-01-26T10:00:00Z',
      createdAt: '2026-10-28T10:00:00Z',
      lastUsedAt: null,
      connector: false,
      token: 'dva_secret',
    })
    render(<AgentsPanel />)

    expect(await screen.findByText('No agent connected yet.')).toBeInTheDocument()
    expect(screen.getByText(`${window.location.origin}/api/mcp`)).toBeInTheDocument()

    fireEvent.change(screen.getByLabelText('Agent name'), { target: { value: ' Claude Code ' } })
    fireEvent.click(screen.getByRole('button', { name: 'Create token' }))
    await waitFor(() => expect(createAgentToken).toHaveBeenCalledWith('Claude Code'))
    expect(await screen.findByText('dva_secret')).toBeInTheDocument()
    expect(
      screen.getByText(
        `claude mcp add --transport http devotion ${window.location.origin}/api/mcp --header "Authorization: Bearer dva_secret"`,
      ),
    ).toBeInTheDocument()
  })

  it('revokes a token', async () => {
    vi.mocked(listAgentTokens).mockResolvedValue([
      {
        id: 'a1',
        name: 'Script',
        expiresAt: '2027-01-26T10:00:00Z',
        createdAt: '2026-10-01T10:00:00Z',
        lastUsedAt: null,
      connector: false,
      },
    ])
    vi.mocked(revokeAgentToken).mockResolvedValue(undefined)
    render(<AgentsPanel />)

    fireEvent.click(await screen.findByRole('button', { name: 'Revoke Script' }))
    await waitFor(() => expect(revokeAgentToken).toHaveBeenCalledWith('a1'))
    expect(await screen.findByText('No agent connected yet.')).toBeInTheDocument()
  })
})
