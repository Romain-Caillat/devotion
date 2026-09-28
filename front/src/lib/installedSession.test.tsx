import { afterEach, describe, expect, it, vi } from 'vitest'
import { render, screen, fireEvent, waitFor } from '@testing-library/react'
import { refreshRequest } from './api'
import { SERVER_ORIGIN_KEY, resetServerOriginForTests, saveServerOrigin } from './serverOrigin'
import { ServerSetupScreen } from '@/features/auth/ServerSetupScreen'

const win = window as unknown as { __TAURI_INTERNALS__?: unknown }

afterEach(() => {
  delete win.__TAURI_INTERNALS__
  localStorage.removeItem(SERVER_ORIGIN_KEY)
  resetServerOriginForTests()
  vi.unstubAllGlobals()
})

const loginBody = (refresh: string) =>
  JSON.stringify({
    data: {
      user: { id: 'u1', email: 'a@example.org', name: 'A', language: 'fr' },
      access_token: 'access',
      refresh_token: refresh,
      access_expires_at: new Date().toISOString(),
    },
  })

describe('installed app session', () => {
  it('refreshes against the configured server with the keychain token, and keeps the rotated one', async () => {
    const invoke = vi.fn(async (cmd: string) => (cmd === 'session_token_get' ? 'old-token' : null))
    win.__TAURI_INTERNALS__ = { invoke }
    saveServerOrigin('https://home.example.org')
    const fetchMock = vi.fn(async () => new Response(loginBody('new-token'), { status: 200, headers: { 'Content-Type': 'application/json' } }))
    vi.stubGlobal('fetch', fetchMock)

    const res = await refreshRequest()

    expect(res.access_token).toBe('access')
    const [url, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit]
    expect(url).toBe('https://home.example.org/api/auth/refresh')
    expect(init.credentials).toBe('omit')
    expect(JSON.parse(init.body as string)).toEqual({ refresh_token: 'old-token' })
    expect(invoke).toHaveBeenCalledWith('session_token_set', { token: 'new-token' })
  })

  it('forgets the keychain token when the server refuses it', async () => {
    const invoke = vi.fn(async (cmd: string) => (cmd === 'session_token_get' ? 'spent' : null))
    win.__TAURI_INTERNALS__ = { invoke }
    saveServerOrigin('https://home.example.org')
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => new Response(JSON.stringify({ error: { code: 'INVALID_REFRESH_TOKEN' } }), { status: 401 })),
    )
    await expect(refreshRequest()).rejects.toBeTruthy()
    expect(invoke).toHaveBeenCalledWith('session_token_set', { token: null })
  })

  it('leaves the browser on its cookie: relative address, no body, nothing kept', async () => {
    const fetchMock = vi.fn(async () => new Response(loginBody('t'), { status: 200, headers: { 'Content-Type': 'application/json' } }))
    vi.stubGlobal('fetch', fetchMock)
    await refreshRequest()
    const [url, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit]
    expect(url).toBe('/api/auth/refresh')
    expect(init.credentials).toBe('include')
    expect(init.body).toBeUndefined()
  })
})

describe('first-run server screen', () => {
  it('keeps the checked address and reloads', async () => {
    win.__TAURI_INTERNALS__ = { invoke: vi.fn() }
    const check = vi.fn(async () => ({ ok: true as const, origin: 'https://home.example.org' }))
    const onSaved = vi.fn()
    render(<ServerSetupScreen check={check} onSaved={onSaved} />)
    fireEvent.change(screen.getByRole('textbox'), { target: { value: 'home.example.org' } })
    fireEvent.click(screen.getByRole('button', { name: /serveur|server/i }))
    await waitFor(() => expect(onSaved).toHaveBeenCalled())
    expect(localStorage.getItem(SERVER_ORIGIN_KEY)).toBe('https://home.example.org')
  })

  it('says why an address is refused and keeps nothing', async () => {
    win.__TAURI_INTERNALS__ = { invoke: vi.fn() }
    const check = vi.fn(async () => ({ ok: false as const, reason: 'unreachable' as const }))
    const onSaved = vi.fn()
    render(<ServerSetupScreen check={check} onSaved={onSaved} />)
    fireEvent.change(screen.getByRole('textbox'), { target: { value: 'nowhere.example' } })
    fireEvent.click(screen.getByRole('button', { name: /serveur|server/i }))
    await waitFor(() => expect(screen.getByRole('alert').textContent).not.toBe(''))
    expect(onSaved).not.toHaveBeenCalled()
    expect(localStorage.getItem(SERVER_ORIGIN_KEY)).toBeNull()
  })
})
