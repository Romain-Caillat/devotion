import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import * as api from '@/lib/api'
import type { WidgetLayoutEntry } from '@/lib/types'
import { PluginWidgetBody } from './PluginWidgetBody'

const widget = (panel = 'main'): WidgetLayoutEntry => ({
  id: 'w1',
  type: 'plugin',
  dataSourceId: null,
  x: 0,
  y: 0,
  w: 2,
  h: 4,
  config: { plugin: 'p1', panel },
})

const PARTS = [
  { type: 'status', tone: 'good', text: { en: 'Online' } },
  { type: 'buttons', action: 'input', items: [{ label: 'Tap', icon: null, value: { kind: 'tap' } }] },
  { type: 'slider', action: 'set', key: 'light', label: 'Light', min: 0, max: 100, value: 40 },
  { type: 'toggle', action: 'set', key: 'invert', label: 'Invert', value: false },
  {
    type: 'order',
    action: 'set',
    key: 'apps',
    label: 'Apps',
    items: [
      { id: 'a', label: 'Lights', on: true },
      { id: 'b', label: 'Sonos', on: true },
    ],
  },
]

const stream = vi.spyOn(api, 'apiStream')
const request = vi.spyOn(api, 'apiRequest')
let push: (panels: unknown) => void

beforeEach(() => {
  stream.mockImplementation(async (_url, options) => {
    const body = new ReadableStream<Uint8Array>({
      start(controller) {
        push = (panels) =>
          controller.enqueue(new TextEncoder().encode(`event: state\ndata: ${JSON.stringify({ panels })}\n\n`))
        options?.signal?.addEventListener('abort', () => controller.error(new Error('aborted')))
        push({ main: PARTS })
      },
    })
    return new Response(body)
  })
  request.mockResolvedValue({ refused: null })
})
afterEach(() => vi.clearAllMocks())

const show = (entry = widget(), unavailable = false) =>
  render(
    <MemoryRouter>
      <PluginWidgetBody entry={entry} unavailable={unavailable} />
    </MemoryRouter>,
  )
const sent = () => request.mock.calls.map(([, options]) => options?.body)

describe('PluginWidgetBody', () => {
  it('follows the plugin and sends what each control declares', async () => {
    show()
    expect(await screen.findByText('Online')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Tap' }))
    const slider = screen.getByRole('slider', { name: 'Light' })
    fireEvent.change(slider, { target: { value: '55' } })
    fireEvent.pointerUp(slider)
    fireEvent.click(screen.getByRole('checkbox', { name: 'Invert' }))
    fireEvent.click(screen.getByRole('button', { name: /Move Sonos up|Monter Sonos/ }))
    expect(sent()).toEqual([
      { action: 'input', key: null, value: { kind: 'tap' } },
      { action: 'set', key: 'light', value: 55 },
      { action: 'set', key: 'invert', value: true },
      { action: 'set', key: 'apps', value: [{ id: 'b', on: true }, { id: 'a', on: true }] },
    ])

    act(() => push({ main: [{ type: 'status', tone: 'off', text: 'Offline' }] }))
    expect(await screen.findByText('Offline')).toBeInTheDocument()
  })

  it('puts a refused control back to what the plugin has', async () => {
    request.mockResolvedValue({ refused: { en: 'No' } })
    show()
    const box = await screen.findByRole('checkbox', { name: 'Invert' })
    fireEvent.click(box)
    await waitFor(() => expect(screen.getByRole('checkbox', { name: 'Invert' })).not.toBeChecked())
  })

  it('shares one stream between panels and closes it with the last', async () => {
    const a = show()
    const b = show(widget('gone'))
    await screen.findByText('Online')
    expect(stream).toHaveBeenCalledTimes(1)
    const signal = stream.mock.calls[0][1]?.signal
    a.unmount()
    expect(signal?.aborted).toBe(false)
    b.unmount()
    expect(signal?.aborted).toBe(true)
  })

  it('asks nothing on a wall, and points to the settings when closed', async () => {
    show(widget(), true)
    expect(stream).not.toHaveBeenCalled()
    stream.mockRejectedValue(new api.ApiError('changed', 'PLUGIN_CHANGED', undefined, 400))
    show()
    expect(await screen.findByRole('link')).toHaveAttribute('href', '/settings#plugins')
  })
})
