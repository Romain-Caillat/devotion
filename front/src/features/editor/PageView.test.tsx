import { render, screen, fireEvent, act, waitFor } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'
import { MemoryRouter, Route, Routes } from 'react-router'
import axe from 'axe-core'
import { PageView } from './PageView'

const mockGetPage = vi.fn()
const mockUpdateBlock = vi.fn()

vi.mock('@/lib/api', () => ({
  getPage: (...args: unknown[]) => mockGetPage(...args),
  updateBlock: (...args: unknown[]) => mockUpdateBlock(...args),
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
  return render(
    <MemoryRouter initialEntries={[`/page/${pageId}`]}>
      <Routes>
        <Route path="page/:id" element={<PageView />} />
      </Routes>
    </MemoryRouter>,
  )
}

describe('PageView', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mockGetPage.mockResolvedValue(testPage)
    mockUpdateBlock.mockResolvedValue({ ...testPage, version: 2, properties: { title: 'Updated' } })
  })

  it('renders page title', async () => {
    renderPageView()
    expect(await screen.findByDisplayValue('My Test Page')).toBeInTheDocument()
  })

  it('shows skeleton while loading', () => {
    mockGetPage.mockReturnValue(new Promise(() => {})) // never resolves
    renderPageView()
    expect(document.querySelector('.animate-pulse')).toBeTruthy()
  })

  it('auto-saves title after debounce', async () => {
    renderPageView()
    const input = await screen.findByDisplayValue('My Test Page')

    await act(async () => {
      fireEvent.change(input, { target: { value: 'New Title' } })
    })

    // Should not have called update yet
    expect(mockUpdateBlock).not.toHaveBeenCalled()

    // Wait for debounce (500ms + buffer)
    await waitFor(
      () => {
        expect(mockUpdateBlock).toHaveBeenCalledWith('test-uuid-1', { title: 'New Title' })
      },
      { timeout: 2000 },
    )
  })

  it('passes axe-core accessibility check', async () => {
    const { container } = renderPageView()
    await screen.findByDisplayValue('My Test Page')
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})
