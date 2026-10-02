import { act, render } from '@testing-library/react'
import { beforeEach, describe, expect, it } from 'vitest'
import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'
import { textIcon, useDocumentTitle } from './documentTitle'

function Screen({ name, icon, skip }: { name: string | null; icon?: string | null; skip?: boolean }) {
  useDocumentTitle(name, { icon, skip })
  return null
}

function SettingsScreen() {
  const { t } = useTranslation('settings')
  useDocumentTitle(t('title'))
  return null
}

const tabIcon = () => document.head.querySelector<HTMLLinkElement>('link[rel="icon"]')

/** The text drawn into an icon's SVG, or null when it does not parse. */
function drawnText(href: string): string | null {
  const svg = decodeURIComponent(href.replace(/^data:image\/svg\+xml,/, ''))
  const doc = new DOMParser().parseFromString(svg, 'image/svg+xml')
  if (doc.querySelector('parsererror')) return null
  return doc.querySelector('text')?.textContent ?? null
}

beforeEach(() => {
  document.title = ''
  document.head.querySelectorAll('link[rel="icon"]').forEach((l) => l.remove())
})

describe('useDocumentTitle', () => {
  it('names the tab after the screen, and gives it back to Devotion on leaving', () => {
    const { unmount } = render(<Screen name="Settings" />)
    expect(document.title).toBe('Settings · Devotion')
    expect(tabIcon()?.getAttribute('href')).toBe('/favicon.png')
    unmount()
    expect(document.title).toBe('Devotion')
  })

  it('says only Devotion while the screen has nothing to name', () => {
    render(<Screen name={null} />)
    expect(document.title).toBe('Devotion')
  })

  it('follows a rename', () => {
    const { rerender } = render(<Screen name="Groceries" />)
    rerender(<Screen name="Groceries for Sunday" />)
    expect(document.title).toBe('Groceries for Sunday · Devotion')
  })

  it("shows the page's icon in place of the logo, and the logo again once it is removed", () => {
    const { rerender, unmount } = render(<Screen name="Garden" icon="🌱" />)
    expect(tabIcon()?.type).toBe('image/svg+xml')
    expect(drawnText(tabIcon()!.href)).toBe('🌱')

    rerender(<Screen name="Garden" icon={null} />)
    expect(tabIcon()?.getAttribute('href')).toBe('/favicon.png')
    expect(tabIcon()?.type).toBe('image/png')

    rerender(<Screen name="Garden" icon="🌱" />)
    unmount()
    expect(tabIcon()?.getAttribute('href')).toBe('/favicon.png')
  })

  it('draws an icon typed as text into an image that still reads', () => {
    expect(drawnText(textIcon('<b> & </b>'))).toBe('<b> & </b>')
  })

  it('leaves the tab alone when this instance does not own it', () => {
    render(<Screen name="Groceries" />)
    const embedded = render(<Screen name="Tasks" icon="✅" skip />)
    expect(document.title).toBe('Groceries · Devotion')
    embedded.unmount()
    expect(document.title).toBe('Groceries · Devotion')
    expect(tabIcon()?.getAttribute('href')).toBe('/favicon.png')
  })

  it('follows the language switch', async () => {
    render(<SettingsScreen />)
    expect(document.title).toBe('Settings · Devotion')
    await act(() => i18n.changeLanguage('fr'))
    expect(document.title).toBe('Réglages · Devotion')
  })
})
