import { afterEach, describe, expect, it } from 'vitest'
import { i18n } from '@/i18n'
import { formatCurrency, formatDate, formatDuration, formatNumber, formatRelativeTime } from './format'

// platform/translate-the-interface — formats follow the language on
// screen, not the browser. Intl inserts narrow no-break spaces in
// French; normalise them so the assertions read plainly.
const plain = (s: string) => s.replace(/[\u202f\u00a0]/g, ' ')

afterEach(async () => {
  await i18n.changeLanguage('en')
})

describe('lib/format', () => {
  it('formats money and numbers the French way in French', async () => {
    await i18n.changeLanguage('fr')
    expect(plain(formatCurrency(1234.5))).toBe('1 234,50 €')
    expect(plain(formatNumber(1234.5))).toBe('1 234,5')
  })

  it('switches format with the language', async () => {
    await i18n.changeLanguage('en')
    expect(formatCurrency(1234.5)).toBe('€1,234.50')
    expect(formatNumber(1234.5)).toBe('1,234.5')
  })

  it('writes dates day first in both languages', async () => {
    const day = new Date(2026, 8, 27, 14, 5)
    await i18n.changeLanguage('fr')
    expect(formatDate(day, { dateStyle: 'long' })).toBe('27 septembre 2026')
    await i18n.changeLanguage('en')
    expect(formatDate(day, { dateStyle: 'long' })).toBe('27 September 2026')
  })

  it('picks the right unit for relative times', async () => {
    const now = new Date(2026, 8, 27, 12, 0)
    await i18n.changeLanguage('fr')
    expect(formatRelativeTime(new Date(2026, 8, 27, 11, 55), now)).toBe('il y a 5 minutes')
    expect(formatRelativeTime(new Date(2026, 8, 29, 12, 0), now)).toBe('après-demain')
  })

  it('writes a length of time in its largest unit', async () => {
    await i18n.changeLanguage('fr')
    expect([5, 1080, 7200, 3_859_846].map((n) => plain(formatDuration(n)))).toEqual(['1 min', '18 min', '2 h', '44 j'])
  })
})
