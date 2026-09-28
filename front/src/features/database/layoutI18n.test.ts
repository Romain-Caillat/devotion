import { afterEach, describe, expect, it } from 'vitest'
import { i18n } from '@/i18n'
import { ApiError } from '@/lib/api'
import { formatUtcDate } from './calendarDate'
import { layoutErrorMessage } from './layoutErrors'

// platform/translate-the-interface — the database layouts follow the
// language on screen: month names, plurals, and error texts.

const APRIL_22 = new Date(Date.UTC(2026, 3, 22))

describe('database layouts in French', () => {
  afterEach(async () => {
    await i18n.changeLanguage('en')
  })

  it('names months in the language on screen', async () => {
    expect(formatUtcDate(APRIL_22, 'd MMMM yyyy')).toBe('22 April 2026')
    await i18n.changeLanguage('fr')
    expect(formatUtcDate(APRIL_22, 'd MMMM yyyy')).toBe('22 avril 2026')
    expect(formatUtcDate(APRIL_22, 'EEEE d MMMM')).toBe('mercredi 22 avril')
  })

  it('counts entries with French plurals (0 takes the singular)', async () => {
    await i18n.changeLanguage('fr')
    const count = (n: number) => i18n.t('databaseLayouts:shared.entryCount', { count: n })
    expect(count(0)).toBe('0 entrée')
    expect(count(1)).toBe('1 entrée')
    expect(count(3)).toBe('3 entrées')
    expect(count(1_000_000)).toBe("1\u202f000\u202f000 d'entrées")
  })

  it('shows a translated fallback, never a raw network error', async () => {
    await i18n.changeLanguage('fr')
    const fallback = i18n.t('databaseLayouts:shared.loadEntriesFailed')
    expect(layoutErrorMessage(new Error('fetch failed'), fallback)).toBe(
      'Impossible de charger les entrées',
    )
  })
})

describe('layoutErrorMessage', () => {
  it("never shows the server's English sentence for a refusal it has no text for", () => {
    const refusal = new ApiError('Calendar name cannot be empty', 'VALIDATION_ERROR', undefined, 400)
    expect(layoutErrorMessage(refusal, 'fallback')).toBe('fallback')
  })

  it('says a coded refusal with its values, numbers in the language on screen', () => {
    const refusal = new ApiError('Too many options (max 1000)', 'VALIDATION_ERROR_TOO_MANY_OPTIONS', undefined, 400, undefined, {
      max: 1000,
    })
    expect(layoutErrorMessage(refusal, 'fallback')).toBe('A column holds at most 1,000 options.')
  })

  it('uses the fallback for any other server failure', () => {
    const boom = new ApiError('database exploded', 'INTERNAL_ERROR', undefined, 500)
    expect(layoutErrorMessage(boom, 'fallback')).toBe('fallback')
  })
})
