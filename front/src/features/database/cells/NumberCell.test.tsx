import { render, screen, fireEvent } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import { NumberCell } from './NumberCell'

describe('NumberCell', () => {
  it('renders the value in read mode', () => {
    render(<NumberCell value={1200} onCommit={vi.fn()} ariaLabel="Amount" />)
    // Locale-dependent formatting uses thin / narrow-no-break spaces
    // between groups — match on the digits only.
    expect(
      screen.getByRole('button', { name: 'Amount' }).textContent,
    ).toMatch(/1.?200/)
  })

  it('commits a finite numeric value on Enter', async () => {
    const onCommit = vi.fn()
    render(<NumberCell value={10} onCommit={onCommit} ariaLabel="Amount" />)
    fireEvent.click(screen.getByRole('button', { name: 'Amount' }))

    const input = (await screen.findByLabelText('Amount')) as HTMLInputElement
    fireEvent.change(input, { target: { value: '42' } })
    fireEvent.keyDown(input, { key: 'Enter' })

    expect(onCommit).toHaveBeenCalledWith(42)
  })

  it('sends null when the input is cleared', async () => {
    const onCommit = vi.fn()
    render(<NumberCell value={10} onCommit={onCommit} ariaLabel="Amount" />)
    fireEvent.click(screen.getByRole('button', { name: 'Amount' }))
    const input = (await screen.findByLabelText('Amount')) as HTMLInputElement
    fireEvent.change(input, { target: { value: '' } })
    fireEvent.keyDown(input, { key: 'Enter' })
    expect(onCommit).toHaveBeenCalledWith(null)
  })

  it('does not call onCommit when clearing an already-empty cell', async () => {
    // Empty → empty round-trips silently (no null-commit spam on blur).
    const onCommit = vi.fn()
    render(<NumberCell value={undefined} onCommit={onCommit} ariaLabel="Amount" />)
    fireEvent.click(screen.getByRole('button', { name: 'Amount' }))
    const input = (await screen.findByLabelText('Amount')) as HTMLInputElement
    fireEvent.keyDown(input, { key: 'Enter' })
    expect(onCommit).not.toHaveBeenCalled()
  })
})
