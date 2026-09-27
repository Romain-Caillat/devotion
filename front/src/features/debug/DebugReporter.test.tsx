import { act, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { sendDebugReport } from '@/lib/api'
import { setDebugMode } from '@/lib/debugMode'
import { uninstallConsoleBuffer } from '@/lib/consoleBuffer'
import { DebugButton } from './DebugButton'
import { DebugModeToggle } from './DebugModeToggle'
import { DebugReporter } from './DebugReporter'

vi.mock('@/lib/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/api')>()),
  sendDebugReport: vi.fn(),
}))

const send = vi.mocked(sendDebugReport)

function Screen({ onSave }: { onSave: () => void }) {
  return (
    <>
      <main>
        <button onClick={onSave} onPointerDown={onSave}>
          Save
        </button>
        <p>Total: 42</p>
      </main>
      <DebugButton />
      <DebugReporter />
    </>
  )
}

beforeEach(() => {
  send.mockReset()
  localStorage.clear()
})

afterEach(() => {
  act(() => setDebugMode(false))
  uninstallConsoleBuffer()
})

describe('debug reporter', () => {
  it('stays out of sight until debug mode is turned on in the settings', () => {
    const first = render(
      <>
        <DebugModeToggle />
        <Screen onSave={() => {}} />
      </>,
    )
    expect(screen.queryByRole('button', { name: 'Debug' })).toBeNull()
    fireEvent.click(screen.getByLabelText('Show the Debug button in the sidebar'))
    expect(screen.getByRole('button', { name: 'Debug' })).toBeInTheDocument()
    // Remembered on this device: still there on the next visit.
    first.unmount()
    render(<Screen onSave={() => {}} />)
    expect(screen.getByRole('button', { name: 'Debug' })).toBeInTheDocument()
  })

  it('picks elements without pressing them, and sends them with the prompt and context', async () => {
    act(() => setDebugMode(true))
    const onSave = vi.fn()
    send.mockResolvedValue({ id: 'r1' })
    render(<Screen onSave={onSave} />)

    fireEvent.click(screen.getByRole('button', { name: 'Debug' }))
    expect(screen.getByText('Click an element to choose it. Esc to cancel.')).toBeInTheDocument()
    const save = screen.getByRole('button', { name: 'Save' })
    fireEvent.pointerDown(save)
    fireEvent.click(save)
    expect(onSave).not.toHaveBeenCalled()

    const card = screen.getByRole('dialog', { name: 'Report' })
    expect(card).toHaveTextContent('button')
    expect(screen.queryByText('Click an element to choose it. Esc to cancel.')).toBeNull()

    // A second element; Esc on a third attempt leaves the list as it is.
    fireEvent.click(screen.getByRole('button', { name: 'Add element' }))
    fireEvent.click(screen.getByText('Total: 42'))
    fireEvent.click(screen.getByRole('button', { name: 'Add element' }))
    fireEvent.keyDown(window, { key: 'Escape' })
    expect(screen.getAllByRole('button', { name: /^Remove / })).toHaveLength(2)

    fireEvent.change(screen.getByLabelText('What is wrong, what should change'), {
      target: { value: 'The total is misaligned' },
    })
    console.error('render failed') // debug mode keeps recent console errors
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Send' }))
    })

    expect(send).toHaveBeenCalledTimes(1)
    const report = send.mock.calls[0][0]
    expect(report.prompt).toBe('The total is misaligned')
    expect(report.elements.map((e) => e.tag)).toEqual(['button', 'p'])
    expect(document.querySelector(report.elements[1].path)).toBe(screen.getByText('Total: 42'))
    expect(report.context.route).toBe(window.location.pathname)
    expect(report.context.console.map((c) => c.message)).toContain('render failed')
    // Sent: the card closes and the app is clickable again.
    expect(screen.queryByRole('dialog')).toBeNull()
    fireEvent.click(save)
    expect(onSave).toHaveBeenCalled()
  })

  it('Esc before choosing anything leaves the app as it was', () => {
    act(() => setDebugMode(true))
    const onSave = vi.fn()
    render(<Screen onSave={onSave} />)
    fireEvent.click(screen.getByRole('button', { name: 'Debug' }))
    fireEvent.keyDown(window, { key: 'Escape' })
    expect(screen.queryByRole('status')).toBeNull()
    expect(screen.queryByRole('dialog')).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))
    expect(onSave).toHaveBeenCalledTimes(1)
  })
})
