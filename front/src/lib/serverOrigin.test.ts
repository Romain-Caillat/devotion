import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  SERVER_ORIGIN_KEY,
  apiUrl,
  checkServerOrigin,
  needsServerOrigin,
  normalizeServerOrigin,
  publicOrigin,
  requestCredentials,
  resetServerOriginForTests,
  resolveServerUrl,
  saveServerOrigin,
  wsOrigin,
} from './serverOrigin'

const win = window as unknown as { __TAURI_INTERNALS__?: unknown }

beforeEach(() => {
  localStorage.removeItem(SERVER_ORIGIN_KEY)
  resetServerOriginForTests()
})
afterEach(() => {
  delete win.__TAURI_INTERNALS__
  localStorage.removeItem(SERVER_ORIGIN_KEY)
  resetServerOriginForTests()
})

describe('server origin', () => {
  it('leaves the web build relative, whatever is stored', () => {
    localStorage.setItem(SERVER_ORIGIN_KEY, 'https://home.example.org')
    expect(needsServerOrigin()).toBe(false)
    expect(apiUrl('/health')).toBe('/api/health')
    expect(resolveServerUrl('/api/files/x?s=1')).toBe('/api/files/x?s=1')
    expect(publicOrigin()).toBe(window.location.origin)
    expect(requestCredentials()).toBe('include')
  })

  it('asks for it once in the installed app, then uses it everywhere', () => {
    win.__TAURI_INTERNALS__ = { invoke: vi.fn() }
    expect(needsServerOrigin()).toBe(true)
    saveServerOrigin('https://home.example.org')
    expect(needsServerOrigin()).toBe(false)
    expect(apiUrl('/graphql')).toBe('https://home.example.org/api/graphql')
    expect(wsOrigin()).toBe('wss://home.example.org')
    expect(resolveServerUrl('/api/files/x?s=1')).toBe('https://home.example.org/api/files/x?s=1')
    expect(resolveServerUrl('https://cdn.example/a.png')).toBe('https://cdn.example/a.png')
    expect(publicOrigin()).toBe('https://home.example.org')
    expect(requestCredentials()).toBe('omit')
  })

  it('reads the kept address back after a restart', () => {
    win.__TAURI_INTERNALS__ = { invoke: vi.fn() }
    localStorage.setItem(SERVER_ORIGIN_KEY, 'https://home.example.org')
    expect(apiUrl('/health')).toBe('https://home.example.org/api/health')
  })

  it('normalizes what people type, and refuses clear text off this machine', () => {
    expect(normalizeServerOrigin('home.example.org')).toBe('https://home.example.org')
    expect(normalizeServerOrigin(' https://home.example.org/app/ ')).toBe('https://home.example.org')
    expect(normalizeServerOrigin('https://home.example.org:8443')).toBe('https://home.example.org:8443')
    expect(normalizeServerOrigin('http://localhost:3333')).toBe('http://localhost:3333')
    expect(normalizeServerOrigin('http://192.168.1.10')).toBeNull()
    expect(normalizeServerOrigin('ftp://home.example.org')).toBeNull()
    expect(normalizeServerOrigin('https://user:pw@home.example.org')).toBeNull()
    expect(normalizeServerOrigin('')).toBeNull()
  })

  it('checks the address against its health route', async () => {
    const ok = vi.fn(async () => new Response(JSON.stringify({ data: { status: 'ok' } }), { status: 200 }))
    expect(await checkServerOrigin('home.example.org', ok as unknown as typeof fetch)).toEqual({
      ok: true,
      origin: 'https://home.example.org',
    })
    expect(ok).toHaveBeenCalledWith('https://home.example.org/api/health', expect.objectContaining({ credentials: 'omit' }))

    const down = vi.fn(async () => {
      throw new TypeError('Failed to fetch')
    })
    expect(await checkServerOrigin('home.example.org', down as unknown as typeof fetch)).toEqual({
      ok: false,
      reason: 'unreachable',
    })
    const other = vi.fn(async () => new Response('<html>', { status: 200 }))
    expect(await checkServerOrigin('home.example.org', other as unknown as typeof fetch)).toEqual({
      ok: false,
      reason: 'notDevotion',
    })
    expect(await checkServerOrigin('http://192.168.1.10', ok as unknown as typeof fetch)).toEqual({
      ok: false,
      reason: 'invalid',
    })
  })
})
