import { render, screen, fireEvent, act, waitFor } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import { MemoryRouter, Route, Routes } from 'react-router'
import axe from 'axe-core'
import { PageView } from './PageView'

const mockGetPage = vi.fn()
const mockUpdateBlock = vi.fn()
const mockListChildBlocks = vi.fn()
const mockCreateChildBlock = vi.fn()

vi.mock('@/lib/api', () => ({
  getPage: (...args: unknown[]) => mockGetPage(...args),
  updateBlock: (...args: unknown[]) => mockUpdateBlock(...args),
  listChildBlocks: (...args: unknown[]) => mockListChildBlocks(...args),
  createChildBlock: (...args: unknown[]) => mockCreateChildBlock(...args),
}))

const testPage = {
  id: 'test-uuid-1',
  type: 'page',
  parentId: null,
  sortOrder: 0,
  version: 1,
  properties: { title: 'My Test Page' },
  encryptionTier: 4,
  alive: true,
  createdBy: null,
  updatedBy: null,
  createdAt: '2026-04-11T00:00:00Z',
  updatedAt: '2026-04-11T00:00:00Z',
}

function renderPageView(pageId = 'test-uuid-1') {
  const onPageUpdated = vi.fn()
  const result = render(
    <MemoryRouter initialEntries={[`/page/${pageId}`]}>
      <Routes>
        <Route path="page/:id" element={<PageView onPageUpdated={onPageUpdated} />} />
      </Routes>
    </MemoryRouter>,
  )
  return { ...result, onPageUpdated }
}

describe('PageView', () => {
  const testTextBlock = {
    id: 'text-block-1',
    type: 'text',
    parentId: 'test-uuid-1',
    sortOrder: 1,
    version: 1,
    properties: { rich_text: [] },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-04-11T00:00:00Z',
    updatedAt: '2026-04-11T00:00:00Z',
  }

  beforeEach(() => {
    vi.clearAllMocks()
    mockGetPage.mockResolvedValue(testPage)
    mockUpdateBlock.mockResolvedValue({ ...testPage, version: 2, properties: { title: 'Updated' } })
    mockListChildBlocks.mockResolvedValue([testTextBlock])
    mockCreateChildBlock.mockResolvedValue(testTextBlock)
  })

  it('renders page title', async () => {
    renderPageView()
    expect(await screen.findByDisplayValue('My Test Page')).toBeInTheDocument()
  })

  it('shows skeleton while loading', () => {
    mockGetPage.mockReturnValue(new Promise(() => {}))
    renderPageView()
    expect(document.querySelector('.animate-pulse')).toBeTruthy()
  })

  it('auto-saves title after debounce', async () => {
    const { onPageUpdated } = renderPageView()
    const input = await screen.findByDisplayValue('My Test Page')

    await act(async () => {
      fireEvent.change(input, { target: { value: 'New Title' } })
    })

    expect(mockUpdateBlock).not.toHaveBeenCalled()

    await waitFor(
      () => {
        expect(mockUpdateBlock).toHaveBeenCalledWith('test-uuid-1', { title: 'New Title' })
      },
      { timeout: 2000 },
    )

    await waitFor(() => {
      expect(onPageUpdated).toHaveBeenCalled()
    })
  })

  it('shows error when page load fails', async () => {
    mockGetPage.mockRejectedValue(new Error('Network error'))
    renderPageView()
    expect(await screen.findByText('Network error')).toBeInTheDocument()
  })

  it('renders BlockEditor with text blocks', async () => {
    renderPageView()
    await screen.findByDisplayValue('My Test Page')
    // BlockEditor should have loaded child blocks
    await waitFor(() => {
      expect(mockListChildBlocks).toHaveBeenCalledWith('test-uuid-1')
    })
    // ProseMirror should be mounted
    await waitFor(() => {
      expect(document.querySelector('.ProseMirror')).toBeTruthy()
    })
  })

  it('creates first text block if page has no children', async () => {
    mockListChildBlocks.mockResolvedValue([])
    renderPageView()
    await screen.findByDisplayValue('My Test Page')
    await waitFor(() => {
      expect(mockCreateChildBlock).toHaveBeenCalledWith('test-uuid-1')
    })
  })

  it('passes axe-core accessibility check', async () => {
    const { container } = renderPageView()
    await screen.findByDisplayValue('My Test Page')
    await waitFor(() => {
      expect(document.querySelector('.ProseMirror')).toBeTruthy()
    })
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})
