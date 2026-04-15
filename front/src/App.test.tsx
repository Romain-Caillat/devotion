import { render, screen, fireEvent } from '@testing-library/react'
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
  createDatabase: vi.fn().mockResolvedValue({
    id: 'test-collection-1',
    type: 'collection',
    parentId: null,
    sortOrder: 0,
    version: 1,
    properties: { schema: [{ name: 'Title', type: 'text' }] },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-13T00:00:00Z',
    updatedAt: '2026-04-13T00:00:00Z',
  }),
  addProperty: vi.fn(),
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
    expect(await screen.findByText('Nothing here yet')).toBeInTheDocument()
  })

  it('shows both create page and create database CTAs in empty state', async () => {
    renderApp()
    expect(await screen.findByText('Create your first page')).toBeInTheDocument()
    expect(screen.getByText('Create your first database')).toBeInTheDocument()
  })

  it('renders sidebar with Pages heading', async () => {
    renderApp()
    expect(await screen.findByText('Pages')).toBeInTheDocument()
  })

  it('has create-new dropdown trigger in sidebar', async () => {
    renderApp()
    expect(
      await screen.findByRole('button', { name: 'Create new' }),
    ).toBeInTheDocument()
  })

  it('opens dropdown with both new page and new database options', async () => {
    renderApp()
    const trigger = await screen.findByRole('button', { name: 'Create new' })
    fireEvent.click(trigger)
    expect(await screen.findByText('New page')).toBeInTheDocument()
    expect(screen.getByText('New database')).toBeInTheDocument()
  })

  it('passes axe-core accessibility check', async () => {
    const { container } = renderApp()
    // Wait for async state to settle
    await screen.findByText('Pages')
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})
