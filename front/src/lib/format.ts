import type { Locale } from 'date-fns'
import { enGB, fr } from 'date-fns/locale'
import type { Locale as DayPickerLocale } from 'react-day-picker'
import { enGB as dayPickerEnGB, fr as dayPickerFr } from 'react-day-picker/locale'
import { currentLanguage } from '@/i18n'
import { INTL_LOCALES, type Language } from '@/i18n/config'

/**
 * platform/translate-the-interface — dates, times, numbers and money in
 * the language on screen. Every `Intl` / `toLocale*` call in the
 * interface goes through here, so switching the language reformats
 * everything and no screen hard-codes `'en'` or `'fr-FR'`.
 *
 * Each helper reads the language at call time: call them while
 * rendering (components re-render on a language change through
 * `useTranslation`), not once at module load.
 */

type DateInput = Date | string | number

function toDate(value: DateInput): Date {
  return value instanceof Date ? value : new Date(value)
}

/** The `Intl` locale tag of the language on screen (`fr-FR`, `en-GB`). */
export function intlLocale(language: Language = currentLanguage()): string {
  return INTL_LOCALES[language]
}

const DATE_FNS_LOCALES: Record<Language, Locale> = { fr, en: enGB }

/** The date-fns locale of the language on screen (month names, week start). */
export function dateFnsLocale(language: Language = currentLanguage()): Locale {
  return DATE_FNS_LOCALES[language]
}

const DAY_PICKER_LOCALES: Record<Language, DayPickerLocale> = { fr: dayPickerFr, en: dayPickerEnGB }

/**
 * The react-day-picker locale of the language on screen: date-fns's
 * month names and week start, plus the picker's own accessibility
 * labels ("Mois suivant"…).
 */
export function dayPickerLocale(language: Language = currentLanguage()): DayPickerLocale {
  return DAY_PICKER_LOCALES[language]
}

/** "27 sept. 2026" / "27 Sept 2026" by default. */
export function formatDate(
  value: DateInput,
  options: Intl.DateTimeFormatOptions = { dateStyle: 'medium' },
): string {
  return new Intl.DateTimeFormat(intlLocale(), options).format(toDate(value))
}

/** "14:05". */
export function formatTime(
  value: DateInput,
  options: Intl.DateTimeFormatOptions = { timeStyle: 'short' },
): string {
  return new Intl.DateTimeFormat(intlLocale(), options).format(toDate(value))
}

/** "27 sept. 2026, 14:05" / "27 Sept 2026, 14:05". */
export function formatDateTime(
  value: DateInput,
  options: Intl.DateTimeFormatOptions = { dateStyle: 'medium', timeStyle: 'short' },
): string {
  return new Intl.DateTimeFormat(intlLocale(), options).format(toDate(value))
}

/** "1 234,5" / "1,234.5". */
export function formatNumber(value: number, options?: Intl.NumberFormatOptions): string {
  return new Intl.NumberFormat(intlLocale(), options).format(value)
}

/** "12,3 Mo" / "12.3 MB": a storage size in the largest unit that
 *  keeps the number at or above 1 (decimal units, like the browser). */
export function formatBytes(bytes: number): string {
  const units = ['byte', 'kilobyte', 'megabyte', 'gigabyte', 'terabyte'] as const
  let value = Math.max(0, bytes)
  let unit = 0
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000
    unit += 1
  }
  return formatNumber(value, {
    style: 'unit',
    unit: units[unit],
    unitDisplay: 'short',
    maximumFractionDigits: unit === 0 ? 0 : 1,
  })
}

/** "1 234,50 €" / "€1,234.50". Euros unless told otherwise. */
export function formatCurrency(
  value: number,
  currency = 'EUR',
  options?: Intl.NumberFormatOptions,
): string {
  return new Intl.NumberFormat(intlLocale(), { style: 'currency', currency, ...options }).format(
    value,
  )
}

/** "18 min", "2 h", "44 j" / "44 days": a length of time in its largest unit. */
export function formatDuration(seconds: number): string {
  const [unit, size] =
    seconds >= 86_400 ? (['day', 86_400] as const) : seconds >= 3600 ? (['hour', 3600] as const) : (['minute', 60] as const)
  return formatNumber(Math.max(1, Math.floor(seconds / size)), { style: 'unit', unit, unitDisplay: 'short' })
}

const RELATIVE_STEPS: [Intl.RelativeTimeFormatUnit, number][] = [
  ['second', 60],
  ['minute', 60],
  ['hour', 24],
  ['day', 7],
  ['week', 4.34524],
  ['month', 12],
  ['year', Number.POSITIVE_INFINITY],
]

/** "il y a 5 minutes" / "5 minutes ago", "dans 2 jours" / "in 2 days". */
export function formatRelativeTime(value: DateInput, now: DateInput = Date.now()): string {
  let amount = (toDate(value).getTime() - toDate(now).getTime()) / 1000
  const rtf = new Intl.RelativeTimeFormat(intlLocale(), { numeric: 'auto' })
  for (const [unit, size] of RELATIVE_STEPS) {
    if (Math.abs(amount) < size) return rtf.format(Math.round(amount), unit)
    amount /= size
  }
  return rtf.format(Math.round(amount), 'year')
}
