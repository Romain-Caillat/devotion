import { render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'
import { beforeEach, describe, expect, it, vi } from 'vitest'

// --- api mock (ApiError must be a real class for `instanceof`) ---
// `vi.hoisted` so the class is available both inside the hoisted
// `vi.mock` factory AND in the test bodies below.
const { MockApiError } = vi.hoisted(() => {
  class MockApiError extends Error {
    code: string
    constructor(message: string, code = 'UNKNOWN_ERROR') {
      super(message)
      this.code = code
    }
  }
  return { MockApiError }
})

vi.mock('@/lib/api', () => ({
  ApiError: MockApiError,
  getShareTokenContext: vi.fn(),
  getBlockGql: vi.fn(),
  registerGuestToken: vi.fn(),
}))

// --- stub the heavy child views so we test GuestView's own logic ---
vi.mock('@/features/editor/PageView', () => ({
  PageView: (props: { readOnly?: boolean; blockId?: string }) => (
    <div
      data-testid="page-view"
      data-readonly={String(props.readOnly)}
      data-blockid={props.blockId}
    />
  ),
}))
vi.mock('@/features/database', () => ({
  DatabaseView: (props: { readOnly?: boolean; blockId?: string }) => (
    <div
      data-testid="database-view"
      data-readonly={String(props.readOnly)}
      data-blockid={props.blockId}
    />
  ),
}))
vi.mock('@/features/dashboard', () => ({
  DashboardView: (props: { wallMode?: boolean; blockId?: string }) => (
    <div
      data-testid="dashboard-view"
      data-wallmode={String(props.wallMode)}
      data-blockid={props.blockId}
    />
  ),
}))

import { GuestView } from './GuestView'
import { getBlockGql, getShareTokenContext, registerGuestToken } from '@/lib/api'

function renderGuest(path = '/share/tok-1') {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route path="/share/:token" element={<GuestView />} />
        <Route path="/share/:token/block/:blockId" element={<GuestView />} />
      </Routes>
    </MemoryRouter>,
  )
}

beforeEach(() => {
  vi.clearAllMocks()
})

describe('GuestView', () => {
  it('resolves context and renders a page read-only', async () => {
    vi.mocked(getShareTokenContext).mockResolvedValue({
      objectId: 'p1',
      blockType: 'page',
      scopedBlocks: ['p1'],
      expiresAt: '2026-06-01T10:00:00Z',
    })
    renderGuest()
    const view = await screen.findByTestId('page-view')
    expect(view).toHaveAttribute('data-readonly', 'true')
    expect(view).toHaveAttribute('data-blockid', 'p1')
    // No edit affordances reach the stub — readOnly is enforced.
    expect(view).toHaveAttribute('data-readonly', 'true')
  })

  it('renders a dashboard in wall mode', async () => {
    vi.mocked(getShareTokenContext).mockResolvedValue({
      objectId: 'd1',
      blockType: 'dashboard',
      scopedBlocks: ['d1'],
      expiresAt: '2026-06-01T10:00:00Z',
    })
    renderGuest()
    const view = await screen.findByTestId('dashboard-view')
    expect(view).toHaveAttribute('data-wallmode', 'true')
    expect(view).toHaveAttribute('data-blockid', 'd1')
  })

  it('renders a database read-only', async () => {
    vi.mocked(getShareTokenContext).mockResolvedValue({
      objectId: 'c1',
      blockType: 'collection',
      scopedBlocks: ['c1'],
      expiresAt: '2026-06-01T10:00:00Z',
    })
    renderGuest()
    const view = await screen.findByTestId('database-view')
    expect(view).toHaveAttribute('data-readonly', 'true')
    expect(view).toHaveAttribute('data-blockid', 'c1')
  })

  it('shows the expired surface when the link does not resolve', async () => {
    vi.mocked(getShareTokenContext).mockRejectedValue(new MockApiError('nope', 'INVALID_SHARE_TOKEN'))
    renderGuest()
    expect(await screen.findByTestId('guest-link-expired')).toBeInTheDocument()
  })

  it('shows not-found when navigating to an out-of-scope block', async () => {
    vi.mocked(getShareTokenContext).mockResolvedValue({
      objectId: 'anchor',
      blockType: 'page',
      scopedBlocks: ['anchor'],
      expiresAt: '2026-06-01T10:00:00Z',
    })
    // Nested route to an out-of-scope block — backend guest gate 404s it.
    vi.mocked(getBlockGql).mockRejectedValue(new MockApiError('Block not found', 'NOT_FOUND'))
    renderGuest('/share/tok-1/block/out-of-scope')
    expect(await screen.findByTestId('guest-not-found')).toBeInTheDocument()
  })

  it('registers the guest token on mount and clears it on unmount', async () => {
    vi.mocked(getShareTokenContext).mockResolvedValue({
      objectId: 'p1',
      blockType: 'page',
      scopedBlocks: ['p1'],
      expiresAt: '2026-06-01T10:00:00Z',
    })
    const { unmount } = renderGuest()
    await waitFor(() => {
      expect(registerGuestToken).toHaveBeenCalledWith('tok-1', expect.any(Function))
    })
    unmount()
    expect(registerGuestToken).toHaveBeenLastCalledWith(null)
  })
})
