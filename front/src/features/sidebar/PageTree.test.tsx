import { render, fireEvent } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import { PageTree } from './PageTree'
import type { Block } from '@/lib/types'

function makePage(id: string, title: string, parentId: string | null = null, sortOrder = 1): Block {
  return {
    id,
    type: 'page',
    parentId,
    sortOrder,
    version: 1,
    properties: { title },
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-01-01T00:00:00Z',
    updatedAt: '2026-01-01T00:00:00Z',
  }
}

describe('PageTree', () => {
  it('renders flat pages', () => {
    const pages = [makePage('a', 'Page A'), makePage('b', 'Page B')]
    const { container } = render(
      <PageTree pages={pages} activePage={undefined} onSelectPage={vi.fn()} />,
    )
    expect(container.textContent).toContain('Page A')
    expect(container.textContent).toContain('Page B')
  })

  it('renders nested tree with indentation', () => {
    const pages = [
      makePage('parent', 'Parent'),
      makePage('child', 'Child', 'parent'),
    ]
    const { container } = render(
      <PageTree pages={pages} activePage={undefined} onSelectPage={vi.fn()} />,
    )
    expect(container.textContent).toContain('Parent')
    // Child is hidden until parent is expanded
    expect(container.textContent).not.toContain('Child')
  })

  it('toggles children on chevron click', () => {
    const pages = [
      makePage('parent', 'Parent'),
      makePage('child', 'Child', 'parent'),
    ]
    const { container } = render(
      <PageTree pages={pages} activePage={undefined} onSelectPage={vi.fn()} />,
    )
    // Click chevron to expand
    const chevronBtn = container.querySelector('[aria-label="Expand"]')!
    fireEvent.click(chevronBtn)
    expect(container.textContent).toContain('Child')

    // Click again to collapse
    fireEvent.click(chevronBtn)
    expect(container.textContent).not.toContain('Child')
  })

  it('highlights active page', () => {
    const pages = [makePage('a', 'Page A'), makePage('b', 'Page B')]
    const { container } = render(
      <PageTree pages={pages} activePage="a" onSelectPage={vi.fn()} />,
    )
    const activeItem = container.querySelector('.bg-sidebar-accent')
    expect(activeItem?.textContent).toContain('Page A')
  })

  it('calls onSelectPage when clicking a page', () => {
    const onSelectPage = vi.fn()
    const pages = [makePage('a', 'Page A')]
    const { getByText } = render(
      <PageTree pages={pages} activePage={undefined} onSelectPage={onSelectPage} />,
    )
    fireEvent.click(getByText('Page A'))
    expect(onSelectPage).toHaveBeenCalledWith('a')
  })

  it('uses tree accessibility roles', () => {
    const pages = [
      makePage('parent', 'Parent'),
      makePage('child', 'Child', 'parent'),
    ]
    const { container } = render(
      <PageTree pages={pages} activePage={undefined} onSelectPage={vi.fn()} />,
    )
    expect(container.querySelector('[role="tree"]')).toBeTruthy()
    expect(container.querySelector('[role="treeitem"]')).toBeTruthy()
    expect(container.querySelector('[aria-expanded]')).toBeTruthy()
  })

  it('shows empty state when no pages', () => {
    const { container } = render(
      <PageTree pages={[]} activePage={undefined} onSelectPage={vi.fn()} />,
    )
    expect(container.textContent).toContain('No pages')
  })
})
