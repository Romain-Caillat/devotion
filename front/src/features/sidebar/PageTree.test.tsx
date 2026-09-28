import { render, fireEvent } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import { PageTree } from './PageTree'
import { makePage } from '@/test-fixtures'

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

  it('calls onSelectPage with the full block when clicking a page', () => {
    const onSelectPage = vi.fn()
    const pageA = makePage('a', 'Page A')
    const { getByText } = render(
      <PageTree pages={[pageA]} activePage={undefined} onSelectPage={onSelectPage} />,
    )
    fireEvent.click(getByText('Page A'))
    expect(onSelectPage).toHaveBeenCalledWith(pageA)
  })

  it('renders a nested list with aria-expanded on collapsible items', () => {
    const pages = [
      makePage('parent', 'Parent'),
      makePage('child', 'Child', 'parent'),
    ]
    const { container } = render(
      <PageTree pages={pages} activePage={undefined} onSelectPage={vi.fn()} />,
    )
    // Semantic <ul><li> tree — we dropped the ARIA tree roles because
    // full tree semantics (roving tabindex, arrow keyboard nav) are
    // more than the sidebar supports today, and a half-implemented
    // role="tree" is worse than none.
    expect(container.querySelectorAll('ul').length).toBeGreaterThan(0)
    expect(container.querySelectorAll('li').length).toBeGreaterThan(0)
    expect(container.querySelector('[aria-expanded]')).toBeTruthy()
  })

  it('draws one indent guide per expanded nesting level', () => {
    const pages = [
      makePage('root', 'Root'),
      makePage('mid', 'Mid', 'root'),
      makePage('leaf', 'Leaf', 'mid'),
    ]
    const { container, queryAllByTestId } = render(
      <PageTree pages={pages} activePage={undefined} onSelectPage={vi.fn()} />,
    )
    // Collapsed: no children shown, so no guide.
    expect(queryAllByTestId('tree-indent-guide')).toHaveLength(0)
    fireEvent.click(container.querySelector('[aria-label="Expand"]')!)
    expect(queryAllByTestId('tree-indent-guide')).toHaveLength(1)
    fireEvent.click(container.querySelector('[aria-label="Expand"]')!)
    expect(queryAllByTestId('tree-indent-guide')).toHaveLength(2)
  })

  it('shows empty state when no pages', () => {
    const { container } = render(
      <PageTree pages={[]} activePage={undefined} onSelectPage={vi.fn()} />,
    )
    expect(container.textContent).toContain('No pages')
  })
})
