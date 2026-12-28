import { act, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { getPasskeyDetailed } from '@/lib/webauthn'
import { resetServerOriginForTests, SERVER_ORIGIN_KEY } from '@/lib/serverOrigin'
import { YubiKeyPrompt } from './YubiKeyPrompt'

const invoke = vi.fn()

beforeEach(() => {
  localStorage.setItem(SERVER_ORIGIN_KEY, 'https://home.example.org')
  resetServerOriginForTests()
  vi.stubGlobal('__TAURI_INTERNALS__', { invoke })
  vi.stubGlobal('navigator', { ...navigator, userAgent: 'Macintosh', maxTouchPoints: 0 })
})
afterEach(() => {
  vi.unstubAllGlobals()
  localStorage.clear()
  resetServerOriginForTests()
})

describe('YubiKeyPrompt', () => {
  it('asks the PIN, then the touch, then goes away', async () => {
    let answer!: (v: unknown) => void
    invoke.mockReturnValue(new Promise((r) => (answer = r)))
    render(<YubiKeyPrompt />)
    expect(screen.queryByRole('dialog')).toBeNull()
    const done = getPasskeyDetailed({ publicKey: { challenge: 'AAE', allowCredentials: [{ id: 'AQ' }] } })

    fireEvent.change(await screen.findByLabelText('YubiKey PIN'), { target: { value: '123456' } })
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
    expect(await screen.findByText('Touch the YubiKey when it blinks.')).toBeInTheDocument()
    expect(invoke.mock.calls[0][1]).toMatchObject({ pin: '123456' })

    await act(async () => {
      answer({ credentialId: 'AQ', authenticatorData: 'Aw', signature: 'BA', userHandle: '', outputs: [] })
      await done
    })
    expect(screen.queryByRole('dialog')).toBeNull()
  })
})
