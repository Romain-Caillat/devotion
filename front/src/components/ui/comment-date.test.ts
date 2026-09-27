import { describe, expect, it } from 'vitest'
import { i18n } from '@/i18n'
import { formatCommentDate } from './comment'

// platform/translate-the-interface — comment ages follow the language.
describe('formatCommentDate', () => {
  const minutesAgo = (n: number) => new Date(Date.now() - n * 60_000)

  it('is compact in English', () => {
    expect(formatCommentDate(minutesAgo(5))).toBe('5m')
    expect(formatCommentDate(minutesAgo(3 * 60))).toBe('3h')
  })

  it('reads naturally in French, and older dates are day-first', async () => {
    await i18n.changeLanguage('fr')
    expect(formatCommentDate(minutesAgo(5))).toBe('5 min')
    expect(formatCommentDate(minutesAgo(3 * 60))).toBe('3 h')
    expect(formatCommentDate(new Date(2026, 0, 31))).toBe('31/01/2026')
  })
})
