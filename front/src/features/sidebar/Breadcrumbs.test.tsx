import { render, fireEvent } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import { Breadcrumbs } from './Breadcrumbs'
import type { Block } from '@/lib/types'

function makePage(id: string, title: string, parentId: string | null = null): Block {
  return {
    id,
    type: 'page',
    parentId,
    sortOrder: 1,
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

describe('Breadcrumbs', () => {
  it('renders nothing for root-level pages', () => {
    const pages = [makePage('a', 'Root Page')]
    const { container } = render(
      <Breadcrumbs pageId="a" pages={pages} onSelectPage={vi.fn()} />,
    )
    expect(container.innerHTML).toBe('')
  })

  it('renders path for nested page', () => {
    const pages = [
      makePage('parent', 'Parent Page'),
      makePage('child', 'Child Page', 'parent'),
    ]
    const { container } = render(
      <Breadcrumbs pageId="child" pages={pages} onSelectPage={vi.fn()} />,
    )
    expect(container.textContent).toContain('Parent Page')
    expect(container.textContent).toContain('Child Page')
  })

  it('makes ancestor segments clickable', () => {
    const onSelectPage = vi.fn()
    const pages = [
      makePage('gp', 'Grandparent'),
      makePage('p', 'Parent', 'gp'),
      makePage('c', 'Child', 'p'),
    ]
    const { getByText } = render(
      <Breadcrumbs pageId="c" pages={pages} onSelectPage={onSelectPage} />,
    )
    fireEvent.click(getByText('Parent'))
    expect(onSelectPage).toHaveBeenCalledWith('p')
  })

  it('does not make current page clickable', () => {
    const pages = [
      makePage('p', 'Parent'),
      makePage('c', 'Child', 'p'),
    ]
    const { container } = render(
      <Breadcrumbs pageId="c" pages={pages} onSelectPage={vi.fn()} />,
    )
    // Current page should be a span, not a button
    const spans = container.querySelectorAll('span.text-foreground')
    expect(spans.length).toBeGreaterThan(0)
    expect(spans[spans.length - 1].textContent).toBe('Child')
  })

  it('has breadcrumbs nav role', () => {
    const pages = [
      makePage('p', 'Parent'),
      makePage('c', 'Child', 'p'),
    ]
    const { container } = render(
      <Breadcrumbs pageId="c" pages={pages} onSelectPage={vi.fn()} />,
    )
    expect(container.querySelector('[aria-label="Breadcrumbs"]')).toBeTruthy()
  })
})
