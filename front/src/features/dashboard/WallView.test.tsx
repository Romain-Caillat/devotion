import { describe, it, expect, vi, beforeEach } from 'vitest'
import { render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'
import { Toaster } from 'sonner'
import { WallView } from './WallView'
import type { Block } from '@/lib/types'

vi.mock('@/lib/api', () => ({
  getPage: vi.fn(),
  updateBlock: vi.fn(),
  getBlocksByIds: vi.fn().mockResolvedValue([]),
  addWidget: vi.fn(),
  patchWidget: vi.fn(),
  removeWidget: vi.fn(),
  patchLayout: vi.fn(),
  listPageTree: vi.fn().mockResolvedValue([]),
  listFilteredCollectionEntries: vi.fn().mockResolvedValue([]),
  createEntry: vi.fn(),
  getBlockGql: vi.fn().mockResolvedValue(null),
  ApiError: class ApiError extends Error {
    code: string
    constructor(message: string, code = 'VALIDATION_ERROR') {
      super(message)
      this.code = code
      this.name = 'ApiError'
    }
  },
}))

let lastSubscriptionCallback:
  | ((e: {
      id: string
      eventType: 'INSERT' | 'UPDATE' | 'DELETE'
      blockType: string
      parentId: string | null
      collectionId: string | null
    }) => void)
  | null = null
vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: (
    cb: (e: {
      id: string
      eventType: 'INSERT' | 'UPDATE' | 'DELETE'
      blockType: string
      parentId: string | null
      collectionId: string | null
    }) => void,
  ) => {
    lastSubscriptionCallback = cb
  },
}))

import { getPage } from '@/lib/api'

function makeDashboard(overrides?: Partial<Block>): Block {
  return {
    id: 'dash-1',
    type: 'dashboard',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: 'Wall', layout: [] },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-28T00:00:00Z',
    updatedAt: '2026-04-28T00:00:00Z',
    ...overrides,
  }
}

function renderWallAt(path: string) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route path="/wall/:id" element={<WallView />} />
      </Routes>
      <Toaster />
    </MemoryRouter>,
  )
}

describe('WallView (Story 3.6)', () => {
  beforeEach(() => {
    vi.useRealTimers()
    vi.mocked(getPage).mockReset()
    lastSubscriptionCallback = null
    document.documentElement.classList.remove('wall')
  })

  it('renders the chromeless wall layout (no Sidebar, no SearchPalette)', async () => {
    vi.mocked(getPage).mockResolvedValue(makeDashboard())
    renderWallAt('/wall/dash-1')

    await waitFor(() => {
      // Static <h1> instead of the editing input.
      expect(
        screen.getByRole('heading', { level: 1, name: /wall/i }),
      ).toBeInTheDocument()
    })
    // The wall surface bypasses <Layout> entirely; no Sidebar is
    // rendered so the editing-route's "Dashboards" section button is
    // absent.
    expect(
      screen.queryByRole('button', { name: /dashboards/i }),
    ).not.toBeInTheDocument()
    // The dashboard title input from /dashboard/:id is not rendered.
    expect(
      screen.queryByLabelText(/dashboard title/i),
    ).not.toBeInTheDocument()
    // The clock timer is present.
    expect(screen.getByRole('timer')).toBeInTheDocument()
  })

  it('applies the "wall" class on <html> on mount and removes it on unmount', async () => {
    vi.mocked(getPage).mockResolvedValue(makeDashboard())
    const { unmount } = renderWallAt('/wall/dash-1')

    await waitFor(() => {
      expect(document.documentElement.classList.contains('wall')).toBe(true)
    })

    unmount()
    expect(document.documentElement.classList.contains('wall')).toBe(false)
  })

  it('forwards the dashboard id from the route param to <DashboardView>', async () => {
    vi.mocked(getPage).mockResolvedValue(makeDashboard({ id: 'abc-9000' }))
    renderWallAt('/wall/abc-9000')

    await waitFor(() => {
      expect(getPage).toHaveBeenCalledWith('abc-9000')
    })
  })

  it('auto-refreshes when a BlockChangeEvent for this dashboard arrives', async () => {
    vi.mocked(getPage).mockResolvedValue(makeDashboard())
    renderWallAt('/wall/dash-1')

    await waitFor(() => {
      expect(getPage).toHaveBeenCalledTimes(1)
    })

    // Simulate a remote UPDATE on the dashboard.
    if (!lastSubscriptionCallback) throw new Error('subscription not set')
    lastSubscriptionCallback({
      id: 'dash-1',
      eventType: 'UPDATE',
      blockType: 'dashboard',
      parentId: null,
      collectionId: null,
    })

    await waitFor(() => {
      expect(getPage).toHaveBeenCalledTimes(2)
    })
  })

  it('cleans up the wall class even when getPage rejects', async () => {
    vi.mocked(getPage).mockRejectedValue(new Error('boom'))
    const { unmount } = renderWallAt('/wall/dash-1')

    await waitFor(() => {
      expect(document.documentElement.classList.contains('wall')).toBe(true)
    })
    unmount()
    expect(document.documentElement.classList.contains('wall')).toBe(false)
  })
})
