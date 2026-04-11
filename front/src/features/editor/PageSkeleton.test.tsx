import { render, screen } from '@testing-library/react'
import { describe, it, expect } from 'vitest'
import { PageSkeleton } from './PageSkeleton'

describe('PageSkeleton', () => {
  it('renders skeleton structure matching page layout', () => {
    const { container } = render(<PageSkeleton />)
    const skeletons = container.querySelectorAll('[data-slot="skeleton"]')
    // 1 title + 4 content lines
    expect(skeletons.length).toBe(5)
  })

  it('has aria-busy and role=status for accessibility', () => {
    render(<PageSkeleton />)
    const status = screen.getByRole('status')
    expect(status).toHaveAttribute('aria-busy', 'true')
    expect(status).toHaveAttribute('aria-label', 'Loading page')
  })
})
