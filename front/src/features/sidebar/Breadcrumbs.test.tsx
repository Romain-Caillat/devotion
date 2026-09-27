import { render, fireEvent, screen } from '@testing-library/react'
import { beforeEach, describe, it, expect, vi } from 'vitest'
import { Breadcrumbs } from './Breadcrumbs'
import { makePage } from '@/test-fixtures'

const viewport = vi.hoisted(() => ({ mobile: false }))
vi.mock('@/hooks/use-is-mobile', () => ({ useIsMobile: () => viewport.mobile }))

function deepPath() {
  return [
    makePage('a', 'Home'),
    makePage('b', 'Projects', 'a'),
    makePage('c', 'Renovation', 'b'),
    makePage('d', 'Kitchen', 'c'),
  ]
}

describe('Breadcrumbs', () => {
  beforeEach(() => {
    viewport.mobile = false
  })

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

  it('lets every level truncate instead of overflowing', () => {
    render(<Breadcrumbs pageId="d" pages={deepPath()} onSelectPage={vi.fn()} />)
    expect(screen.getByRole('navigation', { name: 'Breadcrumbs' })).toHaveClass(
      'min-w-0',
      'overflow-hidden',
    )
    const ancestor = screen.getByRole('button', { name: 'Projects' })
    expect(ancestor).toHaveClass('truncate', 'min-w-0')
    expect(ancestor).toHaveAttribute('title', 'Projects')
    expect(screen.getByText('Kitchen')).toHaveClass('truncate')
  })

  it('on a phone, shows the last two levels behind a menu of the hidden ones', async () => {
    viewport.mobile = true
    const onSelectPage = vi.fn()
    render(<Breadcrumbs pageId="d" pages={deepPath()} onSelectPage={onSelectPage} />)
    expect(screen.queryByRole('button', { name: 'Home' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Projects' })).toBeNull()
    expect(screen.getByRole('button', { name: 'Renovation' })).toBeInTheDocument()
    expect(screen.getByText('Kitchen')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Show parent pages' }))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Projects' }))
    expect(onSelectPage).toHaveBeenCalledWith('b')
  })

  it('on a phone, a two-level path needs no menu', () => {
    viewport.mobile = true
    render(
      <Breadcrumbs
        pageId="c"
        pages={[makePage('p', 'Parent'), makePage('c', 'Child', 'p')]}
        onSelectPage={vi.fn()}
      />,
    )
    expect(screen.queryByRole('button', { name: 'Show parent pages' })).toBeNull()
    expect(screen.getByRole('button', { name: 'Parent' })).toBeInTheDocument()
  })
})
