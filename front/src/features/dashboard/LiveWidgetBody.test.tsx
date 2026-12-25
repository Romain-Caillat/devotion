import { act, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import * as api from '@/lib/api'
import { LIVE_PANELS, parseLive } from '@/lib/live'
import type { WidgetLayoutEntry } from '@/lib/types'
import { LiveWidgetBody } from './LiveWidgetBody'

vi.mock('@/lib/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/api')>()),
  apiRequest: vi.fn(),
}))
const ask = vi.mocked(api.apiRequest)

const widget = (panel: string, w = 2, h = 3): WidgetLayoutEntry => ({
  id: `w-${panel}`,
  type: 'live',
  dataSourceId: null,
  x: 0,
  y: 0,
  w,
  h,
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
    netbird: {
      online: true,
      url: 'https://netbird.test',
      people: [
        { name: 'Alex', devices: ['pc', 'phone'] },
        { name: 'Sam', devices: ['laptop'] },
      ],
      servers: 9,
      serversDown: ['radarr'],
    },
    downloads: {
      apps: [
        { name: 'Radarr', url: 'https://radarr.test', online: true },
        { name: 'Sonarr', url: 'https://sonarr.test', online: false },
      ],
      requests: 2,
      total: 2,
      stuck: 1,
      items: [
        { title: 'Metropolis', detail: null, state: 'stuck', percent: 8, left: null },
        { title: 'Les Vampires', detail: 'S1E3', state: 'downloading', percent: 47, left: 1080 },
      ],
    },
    music: {
      online: true,
      waiting: 17,
      current: [{ title: 'Gymnopédie', artist: 'Satie' }],
      exits: [
        { name: 'direct', rest: 0 },
        { name: 'vpn2', rest: 720 },
      ],
    },
    deploys: {
      deploys: [
        { name: 'devotion', state: 'failed', commit: 'e437d24', subject: 'A change', url: 'https://github.test/c', at: 1 },
        { name: 'homeserver', state: 'drift' },
      ],
    },
    server: {
      uptime: 3_859_846,
      cpu: 38,
      cores: 16,
      memory: { used: 1, total: 2 },
      ioWait: 28,
      disks: [{ name: 'media', used: 3, total: 4, healthy: false }],
      guests: [
        { name: 'media', running: true },
        { name: 'party', running: false },
      ],
    },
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

  it('shows people on the VPN and the servers that left it', async () => {
    ask.mockResolvedValue(answer)
    render(<LiveWidgetBody entry={widget('netbird')} />)
    expect(await screen.findByText('people connected')).toBeInTheDocument()
    expect(screen.getByText('2 devices')).toBeInTheDocument()
    expect(screen.getByText('laptop')).toBeInTheDocument()
    expect(screen.getByText('Server missing: radarr')).toBeInTheDocument()
  })

  it('shows downloads, the stuck ones, and an app that is silent', async () => {
    ask.mockResolvedValue(answer)
    render(<LiveWidgetBody entry={widget('downloads')} />)
    expect(await screen.findByText('Sonarr is not answering.')).toBeInTheDocument()
    expect(screen.getByText('Stuck')).toBeInTheDocument()
    expect(screen.getByText('Les Vampires · S1E3')).toBeInTheDocument()
    expect(screen.getByText('18 mins')).toBeInTheDocument()
    expect(screen.getByText('2 requests to approve in Seerr')).toBeInTheDocument()
  })

  it('shows the music queue and its ways out', async () => {
    ask.mockResolvedValue(answer)
    render(<LiveWidgetBody entry={widget('music')} />)
    expect(await screen.findByText('17')).toBeInTheDocument()
    expect(screen.getByText('Gymnopédie · Satie')).toBeInTheDocument()
    expect(screen.getByText('Resting, 12 mins')).toBeInTheDocument()
  })

  it('shows the last deployment of each project', async () => {
    ask.mockResolvedValue(answer)
    render(<LiveWidgetBody entry={widget('deploys')} />)
    expect(await screen.findByText('Failed')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'A change' })).toHaveAttribute('href', 'https://github.test/c')
    expect(screen.getByText('Differs from GitHub')).toBeInTheDocument()
  })

  it('shows the load, a damaged disk and a stopped machine', async () => {
    ask.mockResolvedValue(answer)
    render(<LiveWidgetBody entry={widget('server')} />)
    expect(await screen.findByText('Up for 44 days')).toBeInTheDocument()
    expect(screen.getByRole('progressbar', { name: 'Media storage' })).toHaveAttribute('aria-valuenow', '75')
    expect(screen.getByText('Errors found on the disk')).toBeInTheDocument()
    expect(screen.getByText(/High/)).toBeInTheDocument()
    expect(screen.getByText('Machine stopped: party')).toBeInTheDocument()
  })

  it('keeps one number and one line when narrow, the whole of it a link', async () => {
    ask.mockResolvedValue(answer)
    render(
      <>
        <LiveWidgetBody entry={widget('jellyfin', 1, 2)} />
        <LiveWidgetBody entry={widget('netbird', 1, 2)} />
        <LiveWidgetBody entry={widget('minecraft', 1, 2)} />
        <LiveWidgetBody entry={widget('music', 1, 2)} />
      </>,
    )
    const jellyfin = await screen.findByRole('link', { name: /1 playing now/ })
    expect(jellyfin).toHaveAttribute('href', 'https://jellyfin.test')
    expect(jellyfin).toHaveTextContent('Alex · Nosferatu')
    // On pause: not counted.
    expect(jellyfin).not.toHaveTextContent('Sam')
    // A server that left matters more than who is there.
    expect(screen.getByRole('link', { name: /2 people connected/ })).toHaveTextContent('Server missing: radarr')
    expect(screen.getByText('players of 20')).toBeInTheDocument()
    expect(screen.getByText('Gymnopédie · Satie')).toBeInTheDocument()
    expect(screen.queryByRole('progressbar')).not.toBeInTheDocument()
  })

  it('keeps the essential when short, what is wrong first', async () => {
    const deploys = [
      { name: 'a', state: 'ok', at: 4 },
      { name: 'b', state: 'ok', at: 5 },
      { name: 'c', state: 'ok', at: 3 },
      { name: 'devotion', state: 'failed', url: 'https://github.test/c', at: 1 },
    ]
    const apps = [...answer.panels.downloads.apps, { name: 'Seerr', url: 'https://seerr.test', online: true }]
    const downloads = { ...answer.panels.downloads, apps }
    ask.mockResolvedValue({ panels: { ...answer.panels, deploys: { deploys }, downloads } })
    render(
      <>
        {['services', 'server', 'downloads', 'deploys'].map((p) => (
          <LiveWidgetBody key={p} entry={widget(p, 2, 2)} />
        ))}
      </>,
    )
    expect(await screen.findByText('1 service down')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Jellyfin' })).toHaveAttribute('href', 'https://jellyfin.test')
    expect(screen.getByText('Down')).toBeInTheDocument()
    expect(screen.getByRole('progressbar', { name: 'Media' })).toHaveAttribute('aria-valuenow', '75')
    expect(
      screen.getByText('Errors found on the disk · Machine stopped: party · Disks very busy'),
    ).toBeInTheDocument()
    expect(screen.getByText('Sonarr is not answering.')).toBeInTheDocument()
    expect(screen.getByText('Les Vampires · S1E3')).toBeInTheDocument()
    expect(screen.getByText('3 projects up to date of 4')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'devotion' })).toHaveAttribute('href', 'https://github.test/c')
    expect(screen.getByRole('link', { name: /2 requests/ })).toHaveAttribute('href', 'https://seerr.test')
    expect(screen.getByText('devotion').compareDocumentPosition(screen.getByText('b'))).toBe(
      Node.DOCUMENT_POSITION_FOLLOWING,
    )
    expect(screen.queryByText('c')).not.toBeInTheDocument()
    expect(screen.getByText('and 1 other')).toBeInTheDocument()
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
      const { services, ...others } = parseLive(raw)
      expect(services).toEqual([])
      expect(Object.values(others).every((panel) => panel === null)).toBe(true)
    }
    const junk = Object.fromEntries(LIVE_PANELS.map((p) => [p, { items: 3, disks: [null], guests: 'x', deploys: [4] }]))
    expect(parseLive({ panels: junk })).toMatchObject({ deploys: [], server: { disks: [], guests: [] } })
  })
})
