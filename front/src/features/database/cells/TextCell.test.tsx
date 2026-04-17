import { render, screen, fireEvent, waitFor } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import { TextCell } from './TextCell'

describe('TextCell', () => {
  it('renders read mode with the current value', () => {
    render(<TextCell value="hello" onCommit={vi.fn()} ariaLabel="Text cell" />)
    expect(
      screen.getByRole('button', { name: 'Text cell' }),
    ).toHaveTextContent('hello')
  })

  it('renders a dash placeholder when the value is absent', () => {
    render(<TextCell value={undefined} onCommit={vi.fn()} ariaLabel="Text cell" />)
    expect(
      screen.getByRole('button', { name: 'Text cell' }),
    ).toHaveTextContent('—')
  })

  it('enters edit mode on click and commits trimmed value on Enter', async () => {
    const onCommit = vi.fn()
    render(<TextCell value="hello" onCommit={onCommit} ariaLabel="Text cell" />)

    fireEvent.click(screen.getByRole('button', { name: 'Text cell' }))
    const input = (await screen.findByLabelText('Text cell')) as HTMLInputElement
    fireEvent.change(input, { target: { value: '  world  ' } })
    fireEvent.keyDown(input, { key: 'Enter' })

    expect(onCommit).toHaveBeenCalledWith('world')
  })

  it('sends null when committed value is empty', async () => {
    const onCommit = vi.fn()
    render(<TextCell value="hello" onCommit={onCommit} ariaLabel="Text cell" />)

    fireEvent.click(screen.getByRole('button', { name: 'Text cell' }))
    const input = (await screen.findByLabelText('Text cell')) as HTMLInputElement
    fireEvent.change(input, { target: { value: '   ' } })
    fireEvent.keyDown(input, { key: 'Enter' })

    expect(onCommit).toHaveBeenCalledWith(null)
  })

  it('Escape cancels edit mode without calling onCommit', async () => {
    const onCommit = vi.fn()
    render(<TextCell value="hello" onCommit={onCommit} ariaLabel="Text cell" />)

    fireEvent.click(screen.getByRole('button', { name: 'Text cell' }))
    const input = (await screen.findByLabelText('Text cell')) as HTMLInputElement
    fireEvent.change(input, { target: { value: 'changed' } })
    fireEvent.keyDown(input, { key: 'Escape' })

    expect(onCommit).not.toHaveBeenCalled()
    await waitFor(() =>
      expect(screen.getByRole('button', { name: 'Text cell' })).toBeInTheDocument(),
    )
  })
})
