import { useEffect } from 'react'
import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'

/**
 * The browser tab follows the screen, like Notion: a page's title (its
 * placeholder when untitled), or a screen's own heading, then
 * "· Devotion"; plain "Devotion" anywhere else. A page's icon replaces
 * the logo as the tab icon.
 *
 * Only the screen a route renders calls this, never a component around
 * it: a parent's effect runs after its child's and would overwrite it.
 * Leaving restores the fixed default, never the value found on arrival,
 * which with two callers in a row is the other screen's.
 */

/** Devotion's logo, the icon index.html starts with. */
const APP_ICON = { href: '/favicon.png', type: 'image/png' } as const

/**
 * A page icon (an emoji, or any text typed in the icon picker) drawn
 * into an SVG image, as a data URL a `<link rel="icon">` can show.
 */
export function textIcon(text: string): string {
  const escaped = text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
  const svg =
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">' +
    `<text x="50" y="50" font-size="80" text-anchor="middle" dominant-baseline="central">${escaped}</text>` +
    '</svg>'
  return `data:image/svg+xml,${encodeURIComponent(svg)}`
}

function showInTab(title: string, icon: { href: string; type: string }): void {
  document.title = title
  let link = document.head.querySelector<HTMLLinkElement>('link[rel="icon"]')
  if (!link) {
    link = document.createElement('link')
    link.rel = 'icon'
    document.head.append(link)
  }
  // The type changes with the image: an SVG announced as PNG can be
  // skipped, and the tab would keep the previous icon.
  link.type = icon.type
  link.href = icon.href
}

interface DocumentTitleOptions {
  /** The block's icon (`blockIcon`); the logo when null. */
  icon?: string | null
  /** This instance does not own the tab (a database embedded in a page). */
  skip?: boolean
}

/**
 * Names the tab after `name`, as the screen shows it. `null` while the
 * screen has nothing to name yet or cannot show what was asked (loading,
 * not found, refused): the tab then says only "Devotion".
 */
export function useDocumentTitle(
  name: string | null,
  { icon = null, skip = false }: DocumentTitleOptions = {},
): void {
  const { t } = useTranslation('shell')
  const title = name ? t('tab.screen', { name }) : t('tab.app')
  useEffect(() => {
    if (skip) return
    showInTab(title, icon ? { href: textIcon(icon), type: 'image/svg+xml' } : APP_ICON)
    return () => showInTab(i18n.t('shell:tab.app'), APP_ICON)
  }, [title, icon, skip])
}
