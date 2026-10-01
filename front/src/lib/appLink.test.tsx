/**
 * access/enforce-encryption-tiers — the app's own address: which pages a
 * link may name, and what the installed app does with one (open the
 * page, nothing else).
 */
import { act, render, screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { MemoryRouter, useLocation } from 'react-router'
import { APP_LINK_EVENT, AppLinkNavigation, appLinkFor, appRouteOf } from './appLink'

const ID = '0b5c3f2e-8d1a-4c6e-9f00-1a2b3c4d5e6f'
const OTHER = 'ffffffff-0000-4000-8000-000000000001'
const win = window as unknown as { __TAURI_INTERNALS__?: unknown }

afterEach(() => {
  delete win.__TAURI_INTERNALS__
})

describe('appLinkFor', () => {
  it('names each page kind the router opens', () => {
    for (const kind of ['page', 'database', 'dashboard', 'view']) {
      expect(appLinkFor(`/${kind}/${ID}`)).toBe(`devotion://open/${kind}/${ID}`)
    }
    expect(appLinkFor(`/page/${ID.toUpperCase()}`)).toBe(`devotion://open/page/${ID}`)
  })

  it('names nothing else', () => {
    for (const path of [
      '/',
      '/settings',
      '/calendar',
      `/share/${ID}`,
      `/wall/${ID}`,
      `/page/${ID}/`,
      `/page/${ID}/edit`,
      '/page/not-an-id',
      `/settings/${ID}`,
      `page/${ID}`,
    ]) {
      expect(appLinkFor(path)).toBeNull()
    }
  })
})

describe('appRouteOf', () => {
  it('refuses a path with a query, a fragment or another origin', () => {
    expect(appRouteOf(`/page/${ID}?unlock=1`)).toBeNull()
    expect(appRouteOf(`/page/${ID}#show`)).toBeNull()
    expect(appRouteOf(`https://evil.example/page/${ID}`)).toBeNull()
    expect(appRouteOf(`//evil.example/page/${ID}`)).toBeNull()
  })
})

function Where() {
  const location = useLocation()
  return <p data-testid="where">{location.pathname + location.search}</p>
}

function mount(take: () => Promise<unknown>) {
  win.__TAURI_INTERNALS__ = {
    invoke: (cmd: string) => (cmd === 'app_link_take' ? take() : Promise.reject(new Error(cmd))),
  }
  render(
    <MemoryRouter initialEntries={['/settings']}>
      <AppLinkNavigation />
      <Where />
    </MemoryRouter>,
  )
}

describe('AppLinkNavigation', () => {
  it('opens the page of the link that launched the app', async () => {
    const take = vi.fn().mockResolvedValueOnce(`/page/${ID}`).mockResolvedValue(null)
    mount(take)
    await waitFor(() => expect(screen.getByTestId('where')).toHaveTextContent(`/page/${ID}`))
  })

  it('opens the page of a link that arrives while it runs', async () => {
    const take = vi.fn().mockResolvedValue(null)
    mount(take)
    await waitFor(() => expect(take).toHaveBeenCalled())
    expect(screen.getByTestId('where')).toHaveTextContent('/settings')

    take.mockResolvedValueOnce(`/database/${OTHER}`)
    act(() => {
      window.dispatchEvent(new Event(APP_LINK_EVENT))
    })
    await waitFor(() => expect(screen.getByTestId('where')).toHaveTextContent(`/database/${OTHER}`))
  })

  it('ignores anything that is not a page route', async () => {
    const take = vi.fn().mockResolvedValue(null)
    mount(take)
    await waitFor(() => expect(take).toHaveBeenCalled())
    for (const bad of ['/settings/danger', `/page/${ID}?unlock=1`, `https://evil.example/page/${ID}`, 42]) {
      take.mockResolvedValueOnce(bad)
      act(() => {
        window.dispatchEvent(new Event(APP_LINK_EVENT))
      })
    }
    await waitFor(() => expect(take).toHaveBeenCalledTimes(5))
    await act(async () => {})
    expect(screen.getByTestId('where')).toHaveTextContent('/settings')
  })

  it('does nothing in a browser', () => {
    render(
      <MemoryRouter initialEntries={['/settings']}>
        <AppLinkNavigation />
        <Where />
      </MemoryRouter>,
    )
    act(() => {
      window.dispatchEvent(new Event(APP_LINK_EVENT))
    })
    expect(screen.getByTestId('where')).toHaveTextContent('/settings')
  })
})
