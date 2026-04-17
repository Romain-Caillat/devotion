import { render, screen, fireEvent } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import { BooleanCell } from './BooleanCell'

describe('BooleanCell', () => {
  it('renders an unchecked checkbox when the value is not true', () => {
    render(<BooleanCell value={false} onCommit={vi.fn()} ariaLabel="Paid" />)
    const checkbox = screen.getByRole('checkbox', { name: 'Paid' }) as HTMLInputElement
    expect(checkbox.checked).toBe(false)
  })

  it('renders a checked checkbox when the value is true', () => {
    render(<BooleanCell value={true} onCommit={vi.fn()} ariaLabel="Paid" />)
    const checkbox = screen.getByRole('checkbox', { name: 'Paid' }) as HTMLInputElement
    expect(checkbox.checked).toBe(true)
  })

  it('commits true / false immediately on toggle (no edit mode)', () => {
    const onCommit = vi.fn()
    render(<BooleanCell value={false} onCommit={onCommit} ariaLabel="Paid" />)
    const checkbox = screen.getByRole('checkbox', { name: 'Paid' })
    fireEvent.click(checkbox)
    expect(onCommit).toHaveBeenCalledWith(true)
  })
})
