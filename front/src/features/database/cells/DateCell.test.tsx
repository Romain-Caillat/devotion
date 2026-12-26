import { render, screen, fireEvent } from '@testing-library/react'
import { describe, it, expect, onTestFinished, vi } from 'vitest'
import { i18n } from '@/i18n'
import { DateCell } from './DateCell'

describe('DateCell', () => {
  it('renders a dash when no value is set', () => {
    render(<DateCell value={undefined} onCommit={vi.fn()} ariaLabel="Due Date" />)
    expect(screen.getByRole('button', { name: 'Due Date' })).toHaveTextContent('—')
  })

  it('renders a formatted date in the language on screen', async () => {
    const { unmount } = render(
      <DateCell value="2026-05-01T00:00:00Z" onCommit={vi.fn()} ariaLabel="Due Date" />,
    )
    expect(screen.getByRole('button', { name: 'Due Date' }).textContent).toMatch(/1 May 2026/)
    unmount()
    // French (reset to English after each test by test-setup).
    await i18n.changeLanguage('fr')
    render(<DateCell value="2026-05-01T00:00:00Z" onCommit={vi.fn()} ariaLabel="Due Date" />)
    expect(screen.getByRole('button', { name: 'Due Date' }).textContent).toMatch(/1 mai 2026/)
  })

  it('opens the calendar popover on click', () => {
    render(
      <DateCell
        value="2026-05-01T00:00:00Z"
        onCommit={vi.fn()}
        ariaLabel="Due Date"
      />,
    )
    const button = screen.getByRole('button', { name: 'Due Date' })
    fireEvent.click(button)
    // Base UI Popover is open when the trigger's data-state flips or the
    // content appears — the simplest signal is to check aria-expanded on
    // the trigger.
    expect(button).toHaveAttribute('data-popup-open')
  })

  it.each([
    ['a plain day', '2026-05-01T00:00:00Z', '2026-05-14T00:00:00Z'],
    ['a value with a time, which it keeps', '2026-05-01T10:25:00Z', '2026-05-14T10:25:00Z'],
  ])('picks another day for %s', async (_, value, expected) => {
    // The picker opens on the current month.
    vi.useFakeTimers({ toFake: ['Date'], now: new Date('2026-05-10T12:00:00Z') })
    onTestFinished(() => void vi.useRealTimers())
    const onCommit = vi.fn()
    render(<DateCell value={value} onCommit={onCommit} ariaLabel="Due Date" />)
    fireEvent.click(screen.getByRole('button', { name: 'Due Date' }))
    fireEvent.click(await screen.findByRole('button', { name: /14 May 2026/ }))
    expect(onCommit).toHaveBeenCalledExactlyOnceWith(expected)
  })
})
