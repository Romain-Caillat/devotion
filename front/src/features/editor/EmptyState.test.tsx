import { fireEvent, render, screen } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import { EmptyState } from './EmptyState'

describe('EmptyState (Story 3.1 — third CTA)', () => {
  it('does NOT render the dashboard CTA when onCreateDashboard is omitted', () => {
    render(<EmptyState onCreatePage={() => {}} onCreateDatabase={() => {}} />)
    expect(
      screen.queryByRole('button', { name: /create your first dashboard/i }),
    ).toBeNull()
  })

  it('renders the dashboard CTA when onCreateDashboard is provided and invokes it on click', () => {
    const onCreateDashboard = vi.fn()
    render(
      <EmptyState
        onCreatePage={() => {}}
        onCreateDatabase={() => {}}
        onCreateDashboard={onCreateDashboard}
      />,
    )
    const cta = screen.getByRole('button', { name: /create your first dashboard/i })
    expect(cta).toBeInTheDocument()
    fireEvent.click(cta)
    expect(onCreateDashboard).toHaveBeenCalledTimes(1)
  })
})
