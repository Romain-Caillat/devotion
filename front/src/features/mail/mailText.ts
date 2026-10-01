import { i18n } from '@/i18n'
import { formatDate, formatDateTime, formatTime } from '@/lib/format'
import { MAIL_ERROR_CODES, type MailErrorCode, type MailPerson } from '@/lib/mail'

const KNOWN = new Set<string>(MAIL_ERROR_CODES)

/** "Mot de passe refusé"… An unknown code reads as "unknown error". */
export function mailErrorText(code: string | null | undefined): string {
  const known: MailErrorCode = code && KNOWN.has(code) ? (code as MailErrorCode) : 'other'
  return i18n.t(`mail:errors.${known}`)
}

/** "1 oct., 14:05": when a mailbox was last copied. */
export function formatSyncedAt(iso: string): string {
  return formatDateTime(iso, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })
}

/** In a list: the time for today, the day for this year, else the full date. */
export function formatListDate(iso: string, now: Date = new Date()): string {
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return ''
  if (date.toDateString() === now.toDateString()) return formatTime(date)
  if (date.getFullYear() === now.getFullYear()) return formatDate(date, { day: 'numeric', month: 'short' })
  return formatDate(date, { dateStyle: 'medium' })
}

/** "Alice Martin <alice@example.com>", or the address alone. */
export function formatPerson(p: MailPerson): string {
  return p.name ? i18n.t('mail:mail.person', { name: p.name, address: p.address }) : p.address
}

/** The name a list shows for a person: their name, else their address. */
export function shortPerson(p: MailPerson): string {
  return p.name || p.address
}
