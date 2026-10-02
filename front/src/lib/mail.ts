import { ApiError, apiBlob, apiRequest } from './api'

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
  'gone',
  'too_large',
  'recipient_refused',
  'message_refused',
  'outcome_unknown',
  'too_many_sends',
  'send_not_configured',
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
  /** capture/send-mails — where this mailbox sends; null: not set. */
  smtp: SmtpSettings | null
}

export interface SmtpSettings {
  host: string
  port: number
  security: 'tls' | 'starttls'
  /** Sending has its own password (not the reading one). */
  own_password: boolean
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
  /** capture/mark-mails-read — read, in Devotion (never told to the real
   *  mailbox). */
  seen: boolean
}

export interface MailAttachment {
  /** Its place among the mail's parts: what `getAttachment` asks for. */
  index: number
  name: string | null
  size: number | null
  mime: string | null
  /** A PDF or a raster image: may open in place. Anything else is saved. */
  previewable: boolean
  /** Its place in the message is known; false until the mail is copied
   *  again after capture/read-mails-as-sent. */
  readable: boolean
}

export interface Mail extends MailSummary {
  cc: MailPerson[]
  /** The mail as plain text (search, "Texte seul"). */
  text: string
  text_truncated: boolean
  /**
   * capture/read-mails-as-sent — the layout, cleaned by the server: no
   * script, no form, and no image address. An embedded image is
   * `cid:<content-id>` (`getInlineImages`), a remote one
   * `cid:devotion-remote-<n>` (`getRemoteImage`). Null: text only.
   */
  html: string | null
  html_truncated: boolean
  remote_images: number
  inline_images: number
  /** This sender's remote images show without asking. */
  images_allowed: boolean
  /** Embedded images left out. */
  attachments: MailAttachment[]
}

export interface InlineImage {
  /** Lowercase, no angle brackets: as in the layout's `cid:` references. */
  cid: string
  mime: string
  /** Base64. */
  data: string
}

/** The prefix a remote image takes in the layout: `cid:devotion-remote-<n>`. */
export const REMOTE_IMAGE_PREFIX = 'devotion-remote-'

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
  /** capture/search-mails — words that must all appear (subject, people,
   *  text), case and accents aside. */
  q?: string
}

/** Newest first. */
export function listMails(query: MailQuery): Promise<MailPage> {
  const qs = new URLSearchParams()
  if (query.mailboxId) qs.set('mailbox_id', query.mailboxId)
  qs.set('folder', query.folder)
  if (query.before) qs.set('before', query.before)
  if (query.q?.trim()) qs.set('q', query.q.trim())
  qs.set('limit', String(Math.min(query.limit ?? 50, MAIL_PAGE_LIMIT)))
  return apiRequest<MailPage>(`/mails?${qs.toString()}`)
}

export function getMail(id: string): Promise<Mail> {
  return apiRequest<Mail>(`/mails/${encodeURIComponent(id)}`)
}

/** The images the layout embeds, read from the mailbox in one go. */
export function getInlineImages(id: string): Promise<InlineImage[]> {
  return apiRequest<InlineImage[]>(`/mails/${encodeURIComponent(id)}/inline-images`)
}

/** The mail's `n`-th remote image, fetched by the server (the sender sees
 *  the server, never this device). */
export async function getRemoteImage(id: string, n: number): Promise<Blob> {
  return (await apiBlob(`/mails/${encodeURIComponent(id)}/remote-images/${n}`)).blob
}

/** One attachment, read from the mailbox now. The blob is typed only
 *  when it may open in place (PDF, raster image); otherwise it is plain
 *  bytes, to save. */
export async function getAttachment(id: string, index: number): Promise<Blob> {
  const { blob, contentType } = await apiBlob(`/mails/${encodeURIComponent(id)}/attachments/${index}`)
  const type = SAFE_TO_OPEN.has(contentType) ? contentType : 'application/octet-stream'
  return blob.type === type ? blob : new Blob([blob], { type })
}

/** What may open under the app's origin: never HTML, SVG or XML. */
const SAFE_TO_OPEN = new Set(['application/pdf', 'image/png', 'image/jpeg', 'image/gif', 'image/webp'])

/** Fired when a screen marks a mail read or unread (the sidebar badge
 *  asks again). */
export const MAILS_CHANGED_EVENT = 'devotion:mails-changed'

/** Read or unread, in Devotion only. */
export async function setMailSeen(id: string, seen: boolean): Promise<{ seen: boolean }> {
  const out = await apiRequest<{ seen: boolean }>(`/mails/${encodeURIComponent(id)}/seen`, {
    method: 'PUT',
    body: { seen },
  })
  window.dispatchEvent(new Event(MAILS_CHANGED_EVENT))
  return out
}

/** Unread mails in the person's inboxes. */
export async function unreadMailCount(): Promise<number> {
  return (await apiRequest<{ count: number }>('/mails/unread-count')).count
}

/** Show (or stop showing) this mail's sender's remote images without asking. */
export function setSenderImages(id: string, allowed: boolean): Promise<{ allowed: boolean }> {
  return apiRequest<{ allowed: boolean }>(`/mails/${encodeURIComponent(id)}/sender-images`, {
    method: 'PUT',
    body: { allowed },
  })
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

// ------------------------------------------------ capture/send-mails

export type DraftKind = 'new' | 'reply' | 'reply_all' | 'forward'

/** `queued`: leaving at `send_after` unless undone; `unknown`: the
 *  connection dropped after the message was handed over, it may have
 *  left. */
export type DraftStatus = 'draft' | 'queued' | 'sending' | 'failed' | 'unknown'

export interface DraftFile {
  id: string
  name: string
  size: number
  mime: string
}

/** An attachment of the source mail that a forward carries. */
export interface ForwardPart {
  index: number
  name: string | null
  size: number | null
  mime: string | null
}

export interface Draft {
  id: string
  mailbox_id: string
  kind: DraftKind
  source_mail_id: string | null
  to: MailPerson[]
  cc: MailPerson[]
  bcc: MailPerson[]
  subject: string
  body: string
  files: DraftFile[]
  forward: ForwardPart[]
  status: DraftStatus
  send_after: string | null
  last_error: MailErrorCode | null
  updated_at: string
}

export interface DraftEdit {
  mailbox_id: string
  to: MailPerson[]
  cc: MailPerson[]
  bcc: MailPerson[]
  subject: string
  body: string
  /** The forwarded attachments kept, by `index`. */
  forward: number[]
}

/** Files added and forwarded attachments, together. */
export const ATTACHMENTS_MAX = 25 * 1024 * 1024

/** A new mail, or a reply, reply-all or forward of `source_mail_id`: the
 *  server prepares the recipients and the thread; the screen gives the
 *  subject and the quoted text, in the person's language. */
export function createDraft(input: {
  kind: DraftKind
  source_mail_id?: string
  mailbox_id?: string
  subject?: string
  body?: string
}): Promise<Draft> {
  return apiRequest<Draft>('/mail-drafts', { method: 'POST', body: { ...input } })
}

export function getDraft(id: string): Promise<Draft> {
  return apiRequest<Draft>(`/mail-drafts/${encodeURIComponent(id)}`)
}

/** Refused while the mail waits its ten seconds or is sending. */
export function saveDraft(id: string, edit: DraftEdit): Promise<Draft> {
  return apiRequest<Draft>(`/mail-drafts/${encodeURIComponent(id)}`, { method: 'PUT', body: { ...edit } })
}

/** Throws the draft away, in Devotion only. */
export function deleteDraft(id: string): Promise<void> {
  return apiRequest<void>(`/mail-drafts/${encodeURIComponent(id)}`, { method: 'DELETE' })
}

export function addDraftFile(id: string, file: File): Promise<DraftFile> {
  return apiRequest<DraftFile>(`/mail-drafts/${encodeURIComponent(id)}/files`, {
    method: 'POST',
    body: file,
    headers: {
      'content-type': file.type || 'application/octet-stream',
      'x-file-name': encodeURIComponent(file.name),
    },
  })
}

export function removeDraftFile(id: string, fileId: string): Promise<void> {
  return apiRequest<void>(`/mail-drafts/${encodeURIComponent(id)}/files/${encodeURIComponent(fileId)}`, {
    method: 'DELETE',
  })
}

/** Leaves in ten seconds unless `cancelSend` is called. */
export function sendDraft(id: string): Promise<Draft> {
  return apiRequest<Draft>(`/mail-drafts/${encodeURIComponent(id)}/send`, { method: 'POST' })
}

export function cancelSend(id: string): Promise<Draft> {
  return apiRequest<Draft>(`/mail-drafts/${encodeURIComponent(id)}/cancel`, { method: 'POST' })
}

/** People the person exchanged mail with, for the recipient fields. */
export function knownPeople(q: string): Promise<MailPerson[]> {
  return apiRequest<MailPerson[]>(`/mail-recipients?q=${encodeURIComponent(q)}`)
}

/** Where a mailbox sends; tested (sign-in, nothing sent) before stored.
 *  `password`: absent keeps the current one, empty goes back to the
 *  reading one. */
export function setMailboxSmtp(
  id: string,
  input: { host: string; port: number; security: 'tls' | 'starttls'; password?: string },
): Promise<Mailbox> {
  return apiRequest<Mailbox>(`/mailboxes/${encodeURIComponent(id)}/smtp`, { method: 'PUT', body: { ...input } })
}
