import { act, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import * as api from '@/lib/api'
import { parseLive } from '@/lib/live'
import type { WidgetLayoutEntry } from '@/lib/types'
import { LiveWidgetBody } from './LiveWidgetBody'

vi.mock('@/lib/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/api')>()),
  apiRequest: vi.fn(),
}))
const ask = vi.mocked(api.apiRequest)

const widget = (panel: string): WidgetLayoutEntry => ({
  id: `w-${panel}`,
  type: 'live',
  dataSourceId: null,
  x: 0,
  y: 0,
  w: 2,
  h: 3,
  config: { panel },
})

const answer = {
  at: 1,
  panels: {
    services: {
      services: [
        { name: 'Jellyfin', url: 'https://jellyfin.test', status: 'up', ms: 12 },
        { name: 'Bibliotek', url: 'javascript:alert(1)', status: 'down', ms: null, icon: 'https://x.test/a.png' },
      ],
    },
    jellyfin: {
      online: true,
      url: 'https://jellyfin.test',
      streams: [
        { user: 'Alex', title: 'Nosferatu', device: 'TV', paused: false, mode: 'video', position: 1350, duration: 5400 },
        { user: 'Sam', title: 'Pilot', device: 'Phone', paused: true, mode: 'direct', position: 5, duration: null },
      ],
    },
    minecraft: { online: true, title: 'Create', address: 'mc.test', playersOnline: 3, playersMax: 20, players: ['Noa'] },
  },
}

describe('LiveWidgetBody', () => {
  beforeEach(() => {
    ask.mockReset()
  })
  afterEach(() => {
    vi.useRealTimers()
  })

  it('shows services and players from one shared request', async () => {
    ask.mockResolvedValue(answer)
    render(
      <>
        <LiveWidgetBody entry={widget('services')} />
        <LiveWidgetBody entry={widget('minecraft')} />
      </>,
    )
    expect(await screen.findByRole('link', { name: /Jellyfin/ })).toHaveAttribute('href', 'https://jellyfin.test')
    expect(screen.getByText('1 service down')).toBeInTheDocument()
    expect(screen.getByText('Noa')).toBeInTheDocument()
    expect(screen.getByText('and 2 others')).toBeInTheDocument()
    expect(ask).toHaveBeenCalledTimes(1)
  })

  it('shows who plays what, how far, and what the server converts', async () => {
    ask.mockResolvedValue(answer)
    render(<LiveWidgetBody entry={widget('jellyfin')} />)
    expect(await screen.findByText('1 playing now')).toBeInTheDocument()
    expect(screen.getByRole('progressbar', { name: /Nosferatu/ })).toHaveAttribute('aria-valuenow', '25')
    expect(screen.getAllByRole('progressbar')).toHaveLength(1)
    expect(screen.getByText('Sam · Phone')).toBeInTheDocument()
    expect(screen.getByText(/converting the picture/i)).toBeInTheDocument()
  })

  it('tells a panel the collector does not send from a server that is off', async () => {
    ask.mockResolvedValueOnce({ panels: {} })
    const { unmount } = render(<LiveWidgetBody entry={widget('jellyfin')} />)
    expect(await screen.findByText('Nothing to show.')).toBeInTheDocument()
    unmount()
    ask.mockResolvedValueOnce({ panels: { jellyfin: { online: false } } })
    render(<LiveWidgetBody entry={widget('jellyfin')} />)
    expect(await screen.findByText('Jellyfin is not answering.')).toBeInTheDocument()
  })

  it('asks again every 15 seconds, and stops once off screen', async () => {
    vi.useFakeTimers()
    ask.mockResolvedValue(answer)
    const { unmount } = render(<LiveWidgetBody entry={widget('services')} />)
    await act(() => vi.advanceTimersByTimeAsync(15_000))
    expect(ask).toHaveBeenCalledTimes(2)
    unmount()
    await vi.advanceTimersByTimeAsync(60_000)
    expect(ask).toHaveBeenCalledTimes(2)
  })

  it('says why when the server refuses', async () => {
    ask.mockRejectedValue(new api.ApiError('no', 'INSUFFICIENT_ROLE_FOR_LIVE', undefined, 403))
    render(<LiveWidgetBody entry={widget('services')} />)
    expect(await screen.findByRole('alert')).toHaveTextContent('Only an administrator')
  })

  it('never asks from a wall or a restricted device', () => {
    render(<LiveWidgetBody entry={widget('services')} unavailable />)
    expect(screen.getByText(/not available on this screen/i)).toBeInTheDocument()
    expect(ask).not.toHaveBeenCalled()
  })
})

describe('parseLive', () => {
  it('drops unsafe addresses and remote images', () => {
    const [, bad] = parseLive(answer).services
    expect(bad).toMatchObject({ url: null, icon: null, status: 'down' })
  })

  it('survives any shape', () => {
    for (const raw of [null, 'x', {}, { panels: { services: { services: [null, 3] } } }]) {
      expect(parseLive(raw)).toEqual({ services: [], minecraft: null, jellyfin: null })
    }
  })
})
