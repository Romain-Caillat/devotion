import { useState } from 'react'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog'
import { resetServerOriginForTests, SERVER_ORIGIN_KEY } from '@/lib/serverOrigin'
import { getPasskeyDetailed } from '@/lib/webauthn'
import { YubiKeyPrompt } from './YubiKeyPrompt'

const ask = () => getPasskeyDetailed({ publicKey: { challenge: 'AAE', allowCredentials: [{ id: 'AQ' }] } })
const outerClosed = vi.fn()

function Outer() {
  const [open, setOpen] = useState(true)
  return (
    <Dialog
      open={open}
      onOpenChange={(o) => {
        setOpen(o)
        if (!o) outerClosed()
      }}
    >
      <DialogContent>
        <DialogTitle>Outer</DialogTitle>
        <input aria-label="value" />
        <button onClick={() => void ask().catch(() => {})}>Save</button>
      </DialogContent>
    </Dialog>
  )
}

beforeEach(() => {
  outerClosed.mockReset()
  localStorage.setItem(SERVER_ORIGIN_KEY, 'https://home.example.org')
  resetServerOriginForTests()
  vi.stubGlobal('__TAURI_INTERNALS__', {
    invoke: vi.fn(async () => ({ credentialId: 'AQ', authenticatorData: 'Aw', signature: 'BA', userHandle: '', outputs: [] })),
  })
  vi.stubGlobal('navigator', { ...navigator, userAgent: 'Macintosh', maxTouchPoints: 0 })
})
afterEach(() => {
  vi.unstubAllGlobals()
  localStorage.clear()
  resetServerOriginForTests()
})

/** A real press: Base UI listens to all three. */
function press(el: Element) {
  fireEvent.pointerDown(el)
  fireEvent.mouseDown(el)
  fireEvent.click(el)
}

async function open() {
  render(
    <>
      <Outer />
      <YubiKeyPrompt />
    </>,
  )
  fireEvent.change(screen.getByLabelText('value'), { target: { value: 'typed' } })
  press(screen.getByRole('button', { name: 'Save' }))
  return screen.findByLabelText('YubiKey PIN')
}

it('takes the PIN over an open dialog, which keeps what was typed', async () => {
  const pin = await open()
  await waitFor(() => expect(pin).toHaveFocus())
  press(pin)
  expect(pin).toHaveFocus()
  fireEvent.change(pin, { target: { value: '123456' } })
  press(screen.getByRole('button', { name: 'Continue' }))
  await waitFor(() => expect(screen.queryByText('Your YubiKey')).toBeNull())
  expect(outerClosed).not.toHaveBeenCalled()
  expect(screen.getByLabelText('value')).toHaveValue('typed')
})

it('Escape closes the PIN form only', async () => {
  fireEvent.keyDown(await open(), { key: 'Escape' })
  await waitFor(() => expect(screen.queryByText('Your YubiKey')).toBeNull())
  expect(outerClosed).not.toHaveBeenCalled()
  expect(screen.getByLabelText('value')).toHaveValue('typed')
})
