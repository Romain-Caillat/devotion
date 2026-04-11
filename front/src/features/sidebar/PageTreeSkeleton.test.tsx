import { render, screen } from '@testing-library/react'
import { describe, it, expect } from 'vitest'
import { PageTreeSkeleton } from './PageTreeSkeleton'

describe('PageTreeSkeleton', () => {
  it('renders skeleton rows', () => {
    const { container } = render(<PageTreeSkeleton />)
    const skeletons = container.querySelectorAll('[data-slot="skeleton"]')
    expect(skeletons.length).toBeGreaterThanOrEqual(5)
  })

  it('has aria-busy and role=status for accessibility', () => {
    render(<PageTreeSkeleton />)
    const status = screen.getByRole('status')
    expect(status).toHaveAttribute('aria-busy', 'true')
    expect(status).toHaveAttribute('aria-label', 'Loading pages')
  })
})
