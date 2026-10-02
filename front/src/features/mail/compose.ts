import { i18n } from '@/i18n'
import { formatDateTime } from '@/lib/format'
import type { DraftKind, Mail, MailPerson } from '@/lib/mail'
import { formatPerson } from './mailText'

/**
 * capture/send-mails — what the screen prepares, in the person's
 * language, before the server prepares recipients and thread: the
 * subject ("RE: …", "TR: …") and the quoted text.
 */

const REPLY_PREFIX = /^\s*(re|ré|réf|aw|sv)\s*:/i
const FORWARD_PREFIX = /^\s*(tr|fwd?|wg)\s*:/i

export function replySubject(subject: string | null): string {
  const s = (subject ?? '').trim()
  return REPLY_PREFIX.test(s) ? s : `${i18n.t('mail:compose.replyPrefix')} ${s}`.trim()
}

export function forwardSubject(subject: string | null): string {
  const s = (subject ?? '').trim()
  return FORWARD_PREFIX.test(s) ? s : `${i18n.t('mail:compose.forwardPrefix')} ${s}`.trim()
}

function quoted(text: string): string {
  return text
    .split(/\r?\n/)
    .map((line) => (line ? `> ${line}` : '>'))
    .join('\n')
}

function sender(m: Mail): string {
  return m.from_address
    ? formatPerson({ name: m.from_name, address: m.from_address })
    : m.from_name || i18n.t('mail:view.unknownSender')
}

/** The body a reply or a forward starts with: two blank lines to write
 *  in, then the original. */
export function startingBody(kind: DraftKind, m: Mail): string {
  const date = m.date ? formatDateTime(m.date, { dateStyle: 'long', timeStyle: 'short' }) : ''
  if (kind === 'forward') {
    const lines = [
      i18n.t('mail:compose.forwardedHeader'),
      `${i18n.t('mail:mail.from')} : ${sender(m)}`,
      date ? `${i18n.t('mail:mail.date')} : ${date}` : '',
      `${i18n.t('mail:compose.subject')} : ${m.subject ?? ''}`,
      m.to.length ? `${i18n.t('mail:mail.to')} : ${m.to.map(formatPerson).join(', ')}` : '',
    ].filter(Boolean)
    return `\n\n${lines.join('\n')}\n\n${m.text}`
  }
  const header = date
    ? i18n.t('mail:compose.quoteHeader', { date, name: sender(m) })
    : i18n.t('mail:compose.quoteHeaderNoDate', { name: sender(m) })
  return `\n\n${header}\n${quoted(m.text)}`
}

/** "Marie Dupont <marie@notaire.fr>", "marie@notaire.fr" or "Marie
 *  <marie@notaire.fr>" typed in a field. Null: not an address. */
export function parsePerson(typed: string): MailPerson | null {
  const s = typed.trim().replace(/[,;]+$/, '')
  const angled = /^(.*)<([^<>\s]+@[^<>\s]+\.[^<>\s]+)>$/.exec(s)
  if (angled) {
    const name = angled[1].trim().replace(/^"(.*)"$/, '$1').trim()
    return { name: name || null, address: angled[2] }
  }
  return /^[^\s<>@]+@[^\s<>@]+\.[^\s<>@]+$/.test(s) ? { name: null, address: s } : null
}
