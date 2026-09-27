import { act, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { unlockSession } from '@/lib/crypto/session'

vi.mock('sonner', () => ({ toast: { success: vi.fn() } }))

import { LockIndicator } from './LockIndicator'

afterEach(() => unlockSession.lockAll())

describe('LockIndicator', () => {
  it('shows only while a level is open, and "Lock now" closes every level', async () => {
    render(<LockIndicator />)
    expect(screen.queryByRole('status')).toBeNull()

    await act(() => unlockSession.unlock('secret', new Uint8Array(32).fill(1), 1))
    expect(screen.getByRole('status')).toHaveTextContent('Secrets open · 15 min')

    fireEvent.click(screen.getByRole('button', { name: 'Lock now' }))
    expect(unlockSession.isUnlocked('secret')).toBe(false)
    expect(screen.queryByRole('status')).toBeNull()
  })
})
