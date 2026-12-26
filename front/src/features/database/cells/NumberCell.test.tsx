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

  it('keeps the value and says so when the text is not a number', async () => {
    const onCommit = vi.fn()
    render(<NumberCell value={10} onCommit={onCommit} ariaLabel="Amount" />)
    fireEvent.click(screen.getByRole('button', { name: 'Amount' }))
    const input = (await screen.findByLabelText('Amount')) as HTMLInputElement
    // What a browser reports for "12e": no value, and `badInput`.
    fireEvent.change(input, { target: { value: '' } })
    Object.defineProperty(input, 'validity', { value: { badInput: true }, configurable: true })
    fireEvent.blur(input)
    expect(onCommit).not.toHaveBeenCalled()
    expect(screen.getByRole('alert')).toHaveTextContent('Enter a number')
    expect(input).toHaveAttribute('aria-invalid', 'true')

    fireEvent.keyDown(input, { key: 'Escape' })
    expect(screen.getByRole('button', { name: 'Amount' })).toHaveTextContent('10')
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
