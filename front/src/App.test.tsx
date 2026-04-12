import { render, screen } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import axe from 'axe-core'
import { Provider as UrqlProvider, Client, fetchExchange } from 'urql'
import App from './App'

// Minimal urql client for tests — subscriptions return empty by default
const testClient = new Client({
  url: '/api/graphql',
  exchanges: [fetchExchange],
})

function renderApp() {
  return render(
    <UrqlProvider value={testClient}>
      <App />
    </UrqlProvider>,
  )
}

// Mock the API module
vi.mock('@/lib/api', () => ({
  listPageTree: vi.fn().mockResolvedValue([]),
  listPages: vi.fn().mockResolvedValue([]),
  createPage: vi.fn().mockResolvedValue({
    id: 'test-uuid-1',
    type: 'page',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: 'Untitled' },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-11T00:00:00Z',
    updatedAt: '2026-04-11T00:00:00Z',
  }),
  getPage: vi.fn().mockResolvedValue({
    id: 'test-uuid-1',
    type: 'page',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { title: 'Test Page' },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-11T00:00:00Z',
    updatedAt: '2026-04-11T00:00:00Z',
  }),
  updateBlock: vi.fn().mockResolvedValue({
    id: 'test-uuid-1',
    type: 'page',
    parentId: null,
    sortOrder: 0,
    version: 2,
    properties: { title: 'Updated' },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-11T00:00:00Z',
    updatedAt: '2026-04-11T00:00:00Z',
  }),
}))

describe('App', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it('renders empty state when no pages', async () => {
    renderApp()
    expect(await screen.findByText('No pages yet')).toBeInTheDocument()
  })

  it('shows create first page button in empty state', async () => {
    renderApp()
    expect(await screen.findByText('Create your first page')).toBeInTheDocument()
  })

  it('renders sidebar with Pages heading', async () => {
    renderApp()
    expect(await screen.findByText('Pages')).toBeInTheDocument()
  })

  it('has new page button in sidebar', async () => {
    renderApp()
    expect(await screen.findByRole('button', { name: 'New Page' })).toBeInTheDocument()
  })

  it('passes axe-core accessibility check', async () => {
    const { container } = renderApp()
    // Wait for async state to settle
    await screen.findByText('Pages')
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})
