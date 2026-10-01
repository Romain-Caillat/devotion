import { ApiError, apiRequest } from './api'

/**
 * capture/sync-mailboxes — the client side of the person's own
 * mailboxes, copied read-only by the server over IMAP, and of the mails
 * copied from them.
 *
 * Every route is private to the signed-in person: a share link or a
 * restricted device is refused before any lookup, and someone else's
 * mailbox or mail answers 404 like an unknown one. The password travels
 * in a request body only and no answer carries it; the address never
 * goes into a query string (request addresses reach the server's logs).
 *
 * Plain `apiRequest` on purpose: mails are never kept for offline use
 * and never go through the offline write queue.
 *
 * Field names follow the shared contract of the ticket (snake_case),
 * unlike most of this API (camelCase).
 */

export const MAIL_ERROR_CODES = [
  'auth_failed',
  'unreachable',
  'timeout',
  'tls',
  'private_address',
  'protocol',
  'too_many_mailboxes',
  'invalid_address',
  'other',
] as const

/** Why a connection, a copy or an add failed. Never carries the password. */
export type MailErrorCode = (typeof MAIL_ERROR_CODES)[number]

export type MailProvider = 'gmail' | 'icloud' | 'fastmail' | 'ovh'

type MailboxStatus = 'pending' | 'syncing' | 'ok' | 'error'

export type MailFolder = 'inbox' | 'sent'

export interface Mailbox {
  id: string
  address: string
  username: string
  host: string
  port: number
  status: MailboxStatus
  message_count: number
  last_synced_at: string | null
  last_error: MailErrorCode | null
  created_at: string
}

export interface MailboxGuess {
  /** Null when the server is unknown (and for Free, never guessed). */
  host: string | null
  port: number
  provider: MailProvider | null
}

/** What adding or testing a mailbox sends. Nothing of it comes back but
 *  the address, the username and the server. */
export interface MailboxInput {
  address: string
  username?: string
  password: string
  host: string
  port: number
}

export interface MailboxTest {
  ok: boolean
  error: MailErrorCode | null
}

export interface MailPerson {
  name: string | null
  address: string
}

export interface MailSummary {
  id: string
  mailbox_id: string
  folder: MailFolder
  from_name: string | null
  from_address: string | null
  to: MailPerson[]
  subject: string | null
  date: string | null
  snippet: string
  has_attachments: boolean
}

interface MailAttachment {
  name: string | null
  size: number | null
  mime: string | null
}

export interface Mail extends MailSummary {
  cc: MailPerson[]
  /** The mail as plain text: never HTML, never a remote image. */
  text: string
  text_truncated: boolean
  attachments: MailAttachment[]
}

export interface MailPage {
  items: MailSummary[]
  /** Pass as `before` to get the next, older page; null on the last one. */
  next_before: string | null
}

/** The largest page the server hands out. */
export const MAIL_PAGE_LIMIT = 100

/** The server, port and provider usually behind an address. */
export function guessMailbox(address: string): Promise<MailboxGuess> {
  return apiRequest<MailboxGuess>('/mailboxes/guess', { method: 'POST', body: { address } })
}

/** Tries the connection. Nothing is stored. */
export function testMailbox(input: MailboxInput): Promise<MailboxTest> {
  return apiRequest<MailboxTest>('/mailboxes/test', { method: 'POST', body: { ...input } })
}

/** The server tests the connection first and refuses with a
 *  `MailErrorCode` (see `mailErrorCode`). */
export function createMailbox(input: MailboxInput): Promise<Mailbox> {
  return apiRequest<Mailbox>('/mailboxes', { method: 'POST', body: { ...input } })
}

export function listMailboxes(): Promise<Mailbox[]> {
  return apiRequest<Mailbox[]>('/mailboxes')
}

/** Erases the mailbox and every mail copied from it. The real mailbox
 *  is not touched. */
export function deleteMailbox(id: string): Promise<void> {
  return apiRequest<void>(`/mailboxes/${encodeURIComponent(id)}`, { method: 'DELETE' })
}

/** Starts a copy now. */
export function syncMailbox(id: string): Promise<Mailbox> {
  return apiRequest<Mailbox>(`/mailboxes/${encodeURIComponent(id)}/sync`, { method: 'POST' })
}

export interface MailQuery {
  /** Omitted: every mailbox of the person. */
  mailboxId?: string
  folder: MailFolder
  before?: string
  limit?: number
}

/** Newest first. */
export function listMails(query: MailQuery): Promise<MailPage> {
  const qs = new URLSearchParams()
  if (query.mailboxId) qs.set('mailbox_id', query.mailboxId)
  qs.set('folder', query.folder)
  if (query.before) qs.set('before', query.before)
  qs.set('limit', String(Math.min(query.limit ?? 50, MAIL_PAGE_LIMIT)))
  return apiRequest<MailPage>(`/mails?${qs.toString()}`)
}

export function getMail(id: string): Promise<Mail> {
  return apiRequest<Mail>(`/mails/${encodeURIComponent(id)}`)
}

const KNOWN = new Set<string>(MAIL_ERROR_CODES)

/** `auth_failed`, `AUTH_FAILED`, `MAILBOX_AUTH_FAILED`… → `auth_failed`. */
function asMailCode(value: unknown): MailErrorCode | null {
  if (typeof value !== 'string') return null
  const lower = value.trim().toLowerCase()
  for (const candidate of [lower, lower.replace(/^(mailbox|mail|imap)_/, '')]) {
    if (KNOWN.has(candidate)) return candidate as MailErrorCode
  }
  return null
}

/**
 * The `MailErrorCode` of a refused add or test, wherever the server put
 * it: the error's code itself (`MAILBOX_AUTH_FAILED`), or an `error` /
 * `code` / `reason` among its params. Null for any other failure
 * (network, session, 429…).
 */
export function mailErrorCode(err: unknown): MailErrorCode | null {
  if (!(err instanceof ApiError)) return null
  return (
    asMailCode(err.code) ??
    asMailCode(err.params?.error) ??
    asMailCode(err.params?.code) ??
    asMailCode(err.params?.reason) ??
    null
  )
}

/** The add was refused because this person already connected the
 *  address (`MAILBOX_INVALID_ADDRESS` with reason `already_added`). */
export function isAlreadyAdded(err: unknown): boolean {
  return err instanceof ApiError && err.params?.reason === 'already_added'
}
