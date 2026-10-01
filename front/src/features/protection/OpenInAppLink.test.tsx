/**
 * access/enforce-encryption-tiers — "Open in the app" on a YubiKey field
 * in the browser: it fires the app's address for the page on screen and
 * keeps the explanation, since the browser cannot tell whether the app
 * is installed.
 */
import { fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const opened = vi.hoisted(() => vi.fn())
vi.mock('@/lib/appLink', async (orig) => ({
  ...(await orig<typeof import('@/lib/appLink')>()),
  openAppLink: opened,
}))

import { OpenInAppLink } from './OpenInAppLink'

const ID = '0b5c3f2e-8d1a-4c6e-9f00-1a2b3c4d5e6f'

beforeEach(() => opened.mockReset())
afterEach(() => window.history.replaceState(null, '', '/'))

describe('OpenInAppLink', () => {
  it('opens the same page in the app and explains what to do if nothing opens', async () => {
    window.history.replaceState(null, '', `/page/${ID}`)
    render(<OpenInAppLink />)

    fireEvent.click(screen.getByRole('button', { name: 'Open in the app' }))

    expect(opened).toHaveBeenCalledWith(`devotion://open/page/${ID}`)
    expect(await screen.findByText(/protected by YubiKey/)).toBeInTheDocument()
    expect(screen.getByText(/Nothing opened\?/)).toBeInTheDocument()
  })

  it('on a page a link cannot name, only explains', async () => {
    window.history.replaceState(null, '', '/settings')
    render(<OpenInAppLink />)

    fireEvent.click(screen.getByRole('button', { name: 'Open in the app' }))

    expect(opened).not.toHaveBeenCalled()
    expect(await screen.findByText(/protected by YubiKey/)).toBeInTheDocument()
    expect(screen.queryByText(/Nothing opened\?/)).toBeNull()
  })
})
