import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { approveOAuth, getAgentAccess, getOAuthClient } from '@/lib/api'
import { OAuthAuthorizeRoute, deniedUrl } from './OAuthAuthorizeRoute'
import { resetAgentAccess } from './agentAccess'

vi.mock('@/lib/api', () => ({
  getOAuthClient: vi.fn(),
  approveOAuth: vi.fn(),
  getAgentAccess: vi.fn(),
}))

const query =
  '?response_type=code&client_id=dvc_1&redirect_uri=https%3A%2F%2Fclaude.ai%2Fcb' +
  '&code_challenge=abc&code_challenge_method=S256&state=s1&resource=https%3A%2F%2Fd.example%2Fapi%2Fmcp'

function renderAt(search: string) {
  return render(
    <MemoryRouter initialEntries={[`/oauth/authorize${search}`]}>
      <OAuthAuthorizeRoute />
    </MemoryRouter>,
  )
}

describe('OAuthAuthorizeRoute', () => {
  const assign = vi.fn()
  beforeEach(() => {
    vi.mocked(getOAuthClient).mockReset()
    vi.mocked(approveOAuth).mockReset()
    resetAgentAccess()
    vi.mocked(getAgentAccess).mockReset().mockResolvedValue({ subjects: [], shared: [] })
    assign.mockReset()
    vi.stubGlobal('location', { ...window.location, assign })
  })
  afterEach(() => vi.unstubAllGlobals())

  it('asks the person, then sends the browser back with the code', async () => {
    vi.mocked(getOAuthClient).mockResolvedValue({ name: 'Claude' })
    vi.mocked(approveOAuth).mockResolvedValue({ redirectTo: 'https://claude.ai/cb?code=c&state=s1' })
    renderAt(query)

    expect(await screen.findByText('Claude')).toBeInTheDocument()
    expect(getOAuthClient).toHaveBeenCalledWith('dvc_1', 'https://claude.ai/cb')
    fireEvent.click(screen.getByRole('button', { name: 'Allow' }))
    await waitFor(() => expect(assign).toHaveBeenCalledWith('https://claude.ai/cb?code=c&state=s1'))
    expect(approveOAuth).toHaveBeenCalledWith({
      clientId: 'dvc_1',
      redirectUri: 'https://claude.ai/cb',
      codeChallenge: 'abc',
      codeChallengeMethod: 'S256',
      state: 's1',
      resource: 'https://d.example/api/mcp',
    })
  })

  it('warns before allowing that nothing is shared with Claude mobile yet', async () => {
    vi.mocked(getOAuthClient).mockResolvedValue({ name: 'Claude' })
    renderAt(query)
    expect(await screen.findByTestId('consent-shares')).toHaveTextContent(
      /Nothing is shared with “Claude mobile” yet/,
    )
  })

  it('counts what Claude mobile already sees', async () => {
    vi.mocked(getOAuthClient).mockResolvedValue({ name: 'Claude' })
    vi.mocked(getAgentAccess).mockResolvedValue({
      subjects: [],
      shared: [
        { blockId: 'inbox', channel: 'mobile', relation: 'editor', title: 'Inbox', blockType: 'page' },
        { blockId: 'trip', channel: 'local', relation: 'viewer', title: 'Trip', blockType: 'page' },
      ],
    })
    renderAt(query)
    expect(await screen.findByTestId('consent-shares')).toHaveTextContent(
      '1 page or database is shared with “Claude mobile”.',
    )
  })

  it('shows nothing to approve for an unknown client', async () => {
    vi.mocked(getOAuthClient).mockRejectedValue(new Error('404'))
    renderAt(query)
    expect(await screen.findByText(/not valid/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Allow' })).not.toBeInTheDocument()
  })

  it('refuses a request that is not an authorization code request', async () => {
    renderAt('?client_id=dvc_1&redirect_uri=https%3A%2F%2Fclaude.ai%2Fcb')
    expect(await screen.findByText(/not valid/)).toBeInTheDocument()
    expect(getOAuthClient).not.toHaveBeenCalled()
  })

  it('denies with the OAuth error, state kept', () => {
    expect(deniedUrl('https://claude.ai/cb?x=1', 's1')).toBe(
      'https://claude.ai/cb?x=1&error=access_denied&state=s1',
    )
  })
})
