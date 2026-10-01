/**
 * access/enforce-encryption-tiers — when an unlock finds no passkey of
 * this device holding a copy, the failure leads straight to Settings ›
 * Data protection › "Give a passkey access".
 */
import { fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { CryptoError } from '@/lib/crypto/errors'
import { setAppNavigator } from '@/lib/appNavigation'

const mocks = vi.hoisted(() => ({ toast: { error: vi.fn(), success: vi.fn() } }))
vi.mock('sonner', () => ({ toast: mocks.toast }))

import { GRANT_PASSKEY_PATH, GrantPasskeyLink, mayNeedGrant, toastProtectionError } from './grantLink'

const cancelled = Object.assign(new Error('The operation either timed out or was not allowed.'), { name: 'NotAllowedError' })
const go = vi.fn()

beforeEach(() => {
  mocks.toast.error.mockReset()
  go.mockReset()
  setAppNavigator(go)
})
afterEach(() => setAppNavigator(null))

describe('the way to give this device access', () => {
  it('is offered when no copy answered or the prompt ended without an answer, not for other failures', () => {
    expect(mayNeedGrant(new CryptoError('NO_KEY_COPY'))).toBe(true)
    expect(mayNeedGrant(cancelled)).toBe(true)
    expect(mayNeedGrant(new CryptoError('WRONG_KEY'))).toBe(false)
    expect(mayNeedGrant(new CryptoError('YUBIKEY_NEEDS_APP'))).toBe(false)
    expect(mayNeedGrant(new Error('offline'))).toBe(false)
  })

  it('a toast carries an action that opens the grant form in Settings', () => {
    toastProtectionError(new CryptoError('NO_KEY_COPY'), 'This field could not be opened.')
    const [text, opts] = mocks.toast.error.mock.calls[0] as [string, { action: { label: string; onClick: () => void } }]
    expect(text).toBe('This field could not be opened.')
    expect(opts.action.label).toBe('Give a passkey access')
    opts.action.onClick()
    expect(go).toHaveBeenCalledWith(GRANT_PASSKEY_PATH)
    expect(GRANT_PASSKEY_PATH).toBe('/settings?protection=grant#protection')

    toastProtectionError(new CryptoError('WRONG_KEY'), 'Wrong key.')
    expect(mocks.toast.error).toHaveBeenLastCalledWith('Wrong key.')
  })

  it('a dialog shows the link under its error', () => {
    const { rerender } = render(<GrantPasskeyLink error={new CryptoError('WRONG_KEY')} />)
    expect(screen.queryByRole('link')).toBeNull()
    rerender(<GrantPasskeyLink error={cancelled} />)
    const link = screen.getByRole('link', { name: 'Give a passkey access' })
    expect(link).toHaveAttribute('href', GRANT_PASSKEY_PATH)
    fireEvent.click(link)
    expect(go).toHaveBeenCalledWith(GRANT_PASSKEY_PATH)
  })
})
