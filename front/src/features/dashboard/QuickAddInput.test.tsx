import { describe, it, expect, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { QuickAddInput } from './QuickAddInput'

describe('QuickAddInput (Story 3.3)', () => {
  it('Enter calls onCommit with the trimmed title and clears the input on success', async () => {
    const onCommit = vi.fn().mockResolvedValue(undefined)
    render(<QuickAddInput onCommit={onCommit} />)
    const input = screen.getByRole('textbox') as HTMLInputElement
    fireEvent.change(input, { target: { value: '  Hello world  ' } })
    fireEvent.keyDown(input, { key: 'Enter' })
    await waitFor(() => expect(onCommit).toHaveBeenCalledWith('Hello world'))
    await waitFor(() => expect(input.value).toBe(''))
  })

  it('Escape clears the input and does not call onCommit', () => {
    const onCommit = vi.fn()
    render(<QuickAddInput onCommit={onCommit} />)
    const input = screen.getByRole('textbox') as HTMLInputElement
    fireEvent.change(input, { target: { value: 'partial' } })
    fireEvent.keyDown(input, { key: 'Escape' })
    expect(onCommit).not.toHaveBeenCalled()
    expect(input.value).toBe('')
  })

  it('renders the failure message inline as role=alert and keeps the typed text', async () => {
    const onCommit = vi.fn().mockRejectedValue(new Error('Network down'))
    render(<QuickAddInput onCommit={onCommit} />)
    const input = screen.getByRole('textbox') as HTMLInputElement
    fireEvent.change(input, { target: { value: 'oops' } })
    fireEvent.keyDown(input, { key: 'Enter' })
    expect(await screen.findByRole('alert')).toHaveTextContent('Failed to add entry')
    expect(input.value).toBe('oops')
  })
})
