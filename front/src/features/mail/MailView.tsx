import { useCallback, useEffect, useId, useRef, useState } from 'react'
import { useLocation, useNavigate, useParams } from 'react-router'
import { useTranslation } from 'react-i18next'
import { useDocumentTitle } from '@/lib/documentTitle'
import { toast } from 'sonner'
import {
  ArrowLeft,
  Download,
  ExternalLink,
  Forward,
  ImageOff,
  Mail as MailIcon,
  MailOpen,
  Paperclip,
  Reply,
  ReplyAll,
  Search,
  SquarePen,
} from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { useIsMobile } from '@/hooks/use-is-mobile'
import { errorText } from '@/features/settings/errorText'
import { formatBytes, formatDateTime } from '@/lib/format'
import {
  createDraft,
  getAttachment,
  getMail,
  listMailboxes,
  listMails,
  mailErrorCode,
  setMailSeen,
  setSenderImages,
  type DraftKind,
  type Mail,
  type MailAttachment,
  type Mailbox,
  type MailFolder,
  type MailSummary,
} from '@/lib/mail'
import { forwardSubject, replySubject, startingBody } from './compose'
import { MailComposer } from './MailComposer'
import { MailFrame } from './MailFrame'
import { formatListDate, formatPerson, mailErrorText, shortPerson } from './mailText'

interface Page {
  items: MailSummary[]
  next: string | null
}

/**
 * capture/sync-mailboxes — the Mails screen: the person's copied mails,
 * newest first, inbox or sent, from one mailbox or all of them.
 *
 * capture/read-mails-as-sent — a mail opens with its layout, in a sealed
 * frame (`MailFrame`): embedded images shown, remote ones only on the
 * person's word, fetched by the server. "Texte seul" renders the text as
 * a React text child (never as markup). Attachments open (PDF, raster
 * images) or save, read from the mailbox on click.
 *
 * Phone: the list, then the mail (Back returns to the list). Wider: both
 * side by side. Nothing here is kept for offline use.
 */
export function MailView() {
  const { t } = useTranslation('mail')
  useDocumentTitle(t('view.title'))
  const { id: openId, draftId } = useParams<{ id?: string; draftId?: string }>()
  const navigate = useNavigate()
  const location = useLocation()
  const isMobile = useIsMobile()
  const filterId = useId()
  const [mailboxes, setMailboxes] = useState<Mailbox[] | null>(null)
  const [mailboxesFailed, setMailboxesFailed] = useState(false)
  const [folder, setFolder] = useState<MailFolder>('inbox')
  // '' = every mailbox.
  const [mailboxFilter, setMailboxFilter] = useState('')
  const [page, setPage] = useState<Page | null>(null)
  const [listFailed, setListFailed] = useState(false)
  const [loadingMore, setLoadingMore] = useState(false)
  // capture/search-mails — what is typed, and what is searched (a pause
  // after the last key).
  const [typed, setTyped] = useState('')
  const [query, setQuery] = useState('')
  const searchId = useId()
  useEffect(() => {
    const timer = setTimeout(() => setQuery(typed.trim()), 300)
    return () => clearTimeout(timer)
  }, [typed])
  // Bumped whenever the question changes (folder, mailbox): an answer to
  // an older question is dropped.
  const generation = useRef(0)

  useEffect(() => {
    let cancelled = false
    listMailboxes()
      .then((list) => !cancelled && setMailboxes(list))
      .catch(() => !cancelled && setMailboxesFailed(true))
    return () => {
      cancelled = true
    }
  }, [])

  // One mailbox: ask for it by name. Several: the filter decides.
  const mailboxId =
    mailboxes && mailboxes.length === 1 ? mailboxes[0].id : mailboxFilter || undefined
  const hasMailboxes = (mailboxes?.length ?? 0) > 0

  useEffect(() => {
    if (!hasMailboxes) return
    const current = ++generation.current
    setPage(null)
    setListFailed(false)
    listMails({ mailboxId, folder, ...(query ? { q: query } : {}) })
      .then((p) => {
        if (generation.current === current) setPage({ items: p.items, next: p.next_before })
      })
      .catch(() => {
        if (generation.current === current) setListFailed(true)
      })
  }, [hasMailboxes, mailboxId, folder, query])

  const loadMore = async () => {
    if (!page?.next || loadingMore) return
    const current = generation.current
    setLoadingMore(true)
    try {
      const next = await listMails({ mailboxId, folder, before: page.next, ...(query ? { q: query } : {}) })
      if (generation.current !== current) return
      setPage((prev) => {
        if (!prev) return prev
        // Two mails sharing the resume date may come back twice.
        const seen = new Set(prev.items.map((m) => m.id))
        return { items: [...prev.items, ...next.items.filter((m) => !seen.has(m.id))], next: next.next_before }
      })
    } catch (err) {
      if (generation.current === current) toast.error(errorText(err, 'mail', t('view.loadFailed')))
    } finally {
      setLoadingMore(false)
    }
  }

  // capture/mark-mails-read — the reader says when a mail turned read or
  // unread; the list follows without asking again.
  const onSeen = useCallback((id: string, seen: boolean) => {
    setPage((prev) => prev && { ...prev, items: prev.items.map((m) => (m.id === id ? { ...m, seen } : m)) })
  }, [])

  // capture/send-mails — writing: from where the composer was opened,
  // so closing it returns there.
  const startDraft = useCallback(
    async (input: Parameters<typeof createDraft>[0]) => {
      try {
        const d = await createDraft(input)
        navigate(`/mails/draft/${encodeURIComponent(d.id)}`, {
          state: { from: location.pathname },
        })
      } catch {
        toast.error(t('compose.failed'))
      }
    },
    [navigate, location.pathname, t],
  )
  const composerFrom = (location.state as { from?: string } | null)?.from
  const closeComposer = useCallback(
    (sent: boolean) => navigate(composerFrom && !sent ? composerFrom : '/mails', { replace: true }),
    [navigate, composerFrom],
  )
  const composer = draftId && <MailComposer draftId={draftId} onClose={closeComposer} />

  const openMail = (id: string) =>
    navigate(`/mails/${encodeURIComponent(id)}`, { state: { fromMailList: true } })
  // Opened from the list: step back, so the system Back gesture does not
  // reopen the mail. Opened from a link: replace it with the list.
  const openedFromList = (location.state as { fromMailList?: boolean } | null)?.fromMailList === true
  const backToList = useCallback(() => {
    if (openedFromList) navigate(-1)
    else navigate('/mails', { replace: true })
  }, [navigate, openedFromList])

  const title = <h1 className="text-2xl font-semibold text-foreground">{t('view.title')}</h1>

  if (mailboxesFailed) {
    return (
      <div className="flex min-w-0 flex-1 flex-col gap-4 overflow-y-auto px-4 py-6 md:px-12 md:py-8">
        {title}
        <p role="alert" className="text-sm text-destructive">
          {t('view.loadFailed')}
        </p>
      </div>
    )
  }

  if (mailboxes === null) {
    return (
      <div className="flex min-w-0 flex-1 flex-col gap-4 px-4 py-6 md:px-12 md:py-8">
        {title}
        <p className="text-sm text-muted-foreground" aria-busy="true">
          {t('view.loading')}
        </p>
      </div>
    )
  }

  if (mailboxes.length === 0) {
    return (
      <div className="flex min-w-0 flex-1 flex-col overflow-y-auto px-4 py-6 md:px-12 md:py-8">
        {title}
        <div className="flex flex-1 flex-col items-center justify-center gap-3 py-12 text-center">
          <MailIcon size={32} className="text-muted-foreground" aria-hidden />
          <h2 className="text-lg font-semibold">{t('empty.title')}</h2>
          <p className="max-w-sm text-sm text-muted-foreground">{t('empty.hint')}</p>
          <Button type="button" onClick={() => navigate('/settings#mails')}>
            {t('empty.action')}
          </Button>
        </div>
      </div>
    )
  }

  // Phone: writing takes the whole screen.
  if (isMobile && composer) {
    return <div className="relative flex min-w-0 flex-1 flex-col overflow-y-auto px-4 py-4">{composer}</div>
  }

  // Phone: the open mail takes the whole screen.
  if (isMobile && openId) {
    return (
      <div className="relative flex min-w-0 flex-1 flex-col overflow-y-auto px-4 py-4">
        <MailReader id={openId} onBack={backToList} onSeen={onSeen} onWrite={startDraft} />
      </div>
    )
  }

  const list = (
    <div className="flex min-h-0 flex-col">
      <div className="flex flex-col gap-3 border-b border-border px-4 pb-3 pt-6 md:pt-8">
        <div className="flex items-center gap-2">
          <div className="min-w-0 flex-1">{title}</div>
          <Button
            type="button"
            size="sm"
            onClick={() => void startDraft({ kind: 'new', ...(mailboxFilter ? { mailbox_id: mailboxFilter } : {}) })}
          >
            <SquarePen size={14} aria-hidden />
            {t('compose.new')}
          </Button>
        </div>
        <div className="relative">
          <label htmlFor={searchId} className="sr-only">
            {t('view.search')}
          </label>
          <Search
            size={14}
            className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-muted-foreground"
            aria-hidden
          />
          <input
            id={searchId}
            type="search"
            value={typed}
            onChange={(e) => setTyped(e.target.value)}
            placeholder={t('view.searchPlaceholder')}
            className="w-full rounded-md border border-input bg-background py-1.5 pl-8 pr-2 text-sm focus:outline-none focus:ring-1 focus:ring-ring pointer-coarse:min-h-11"
          />
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Tabs value={folder} onValueChange={(v) => setFolder(v as MailFolder)}>
            <TabsList aria-label={t('view.folders')}>
              <TabsTrigger value="inbox">{t('view.inbox')}</TabsTrigger>
              <TabsTrigger value="sent">{t('view.sent')}</TabsTrigger>
            </TabsList>
          </Tabs>
          {mailboxes.length > 1 && (
            <>
              <label htmlFor={filterId} className="sr-only">
                {t('view.mailbox')}
              </label>
              <select
                id={filterId}
                value={mailboxFilter}
                onChange={(e) => setMailboxFilter(e.target.value)}
                className="min-w-0 max-w-full rounded-md border border-input bg-background px-2 py-1 text-sm focus:outline-none focus:ring-1 focus:ring-ring pointer-coarse:min-h-11"
              >
                <option value="">{t('view.allMailboxes')}</option>
                {mailboxes.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.address}
                  </option>
                ))}
              </select>
            </>
          )}
        </div>
      </div>
      {/* `relative`: the rows' screen-reader labels are positioned, and
          outside a positioned scroll area they stretched the whole page. */}
      <div className="relative min-h-0 flex-1 overflow-y-auto">
        {listFailed ? (
          <p role="alert" className="px-4 py-6 text-sm text-destructive">
            {t('view.loadFailed')}
          </p>
        ) : page === null ? (
          <p className="px-4 py-6 text-sm text-muted-foreground" aria-busy="true">
            {t('view.loading')}
          </p>
        ) : page.items.length === 0 ? (
          <p className="px-4 py-6 text-sm text-muted-foreground">
            {query ? t('view.noMatch', { query }) : t('view.emptyFolder')}
          </p>
        ) : (
          <>
            <ul aria-label={t('view.listLabel')} className="divide-y divide-border">
              {page.items.map((m) => (
                <li key={m.id}>
                  <MailRow mail={m} folder={folder} active={m.id === openId} onOpen={openMail} />
                </li>
              ))}
            </ul>
            {page.next && (
              <div className="flex justify-center px-4 py-3 max-md:pb-24">
                <Button type="button" variant="outline" size="sm" disabled={loadingMore} onClick={() => void loadMore()}>
                  {loadingMore ? t('view.loadingMore') : t('view.more')}
                </Button>
              </div>
            )}
          </>
        )}
      </div>
    </div>
  )

  if (isMobile) return <div className="flex min-h-0 min-w-0 flex-1 flex-col">{list}</div>

  return (
    <div className="flex min-h-0 min-w-0 flex-1">
      <div className="flex w-96 shrink-0 flex-col border-r border-border">{list}</div>
      <div className="relative min-w-0 flex-1 overflow-y-auto px-8 py-8">
        {composer ? (
          composer
        ) : openId ? (
          <MailReader id={openId} onSeen={onSeen} onWrite={startDraft} />
        ) : (
          <p className="text-sm text-muted-foreground">{t('view.pick')}</p>
        )}
      </div>
    </div>
  )
}

function MailRow({
  mail: m,
  folder,
  active,
  onOpen,
}: {
  mail: MailSummary
  folder: MailFolder
  active: boolean
  onOpen: (id: string) => void
}) {
  const { t } = useTranslation('mail')
  const who =
    folder === 'sent'
      ? t('view.toList', { names: m.to.map(shortPerson).join(', ') })
      : m.from_name || m.from_address || t('view.unknownSender')
  // A sent mail is the person's own: never shown as unread.
  const unread = folder === 'inbox' && !m.seen
  return (
    <button
      type="button"
      onClick={() => onOpen(m.id)}
      aria-current={active ? 'true' : undefined}
      className={`flex w-full min-w-0 flex-col gap-0.5 px-4 py-2.5 text-left hover:bg-muted focus:outline-none focus-visible:bg-muted ${
        active ? 'bg-muted' : ''
      }`}
    >
      <span className="flex min-w-0 items-baseline gap-2">
        {unread && (
          <>
            <span className="size-2 shrink-0 self-center rounded-full bg-primary" aria-hidden />
            <span className="sr-only">{t('view.unread')}</span>
          </>
        )}
        <span className={`min-w-0 flex-1 truncate text-sm ${unread ? 'font-semibold' : 'font-medium'}`}>{who}</span>
        {m.has_attachments && (
          <>
            <Paperclip size={12} className="shrink-0 text-muted-foreground" aria-hidden />
            <span className="sr-only">{t('view.hasAttachments')}</span>
          </>
        )}
        {m.date && (
          <time dateTime={m.date} className="shrink-0 text-xs text-muted-foreground">
            {formatListDate(m.date)}
          </time>
        )}
      </span>
      <span className={`truncate text-sm ${unread ? 'font-semibold' : ''}`}>{m.subject || t('view.noSubject')}</span>
      {m.snippet && <span className="line-clamp-2 text-xs text-muted-foreground">{m.snippet}</span>}
    </button>
  )
}

/** One mail. `onBack` adds the phone's way back to the list; `onSeen`
 *  tells the list when the mail turned read or unread. */
function MailReader({
  id,
  onBack,
  onSeen,
  onWrite,
}: {
  id: string
  onBack?: () => void
  onSeen?: (id: string, seen: boolean) => void
  /** capture/send-mails — reply, reply all, forward. */
  onWrite?: (input: { kind: DraftKind; source_mail_id: string; subject: string; body: string }) => void
}) {
  const { t } = useTranslation('mail')
  const headingId = useId()
  const [mail, setMail] = useState<Mail | null>(null)
  const [failed, setFailed] = useState(false)
  const [view, setView] = useState<'layout' | 'text'>('layout')
  const [showRemote, setShowRemote] = useState(false)
  const [savingSender, setSavingSender] = useState(false)

  useEffect(() => {
    let cancelled = false
    setMail(null)
    setFailed(false)
    setView('layout')
    setShowRemote(false)
    getMail(id)
      .then((m) => {
        if (cancelled) return
        setMail(m)
        setShowRemote(m.images_allowed)
        // Opened: read. In Devotion only; a failure leaves it unread.
        if (!m.seen && m.folder === 'inbox') {
          setMailSeen(m.id, true)
            .then(() => {
              if (cancelled) return
              setMail((cur) => (cur && cur.id === m.id ? { ...cur, seen: true } : cur))
              onSeen?.(m.id, true)
            })
            .catch(() => {})
        }
      })
      .catch(() => !cancelled && setFailed(true))
    return () => {
      cancelled = true
    }
    // onSeen is a notification: a new function must not reopen the mail.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id])

  const back = onBack && (
    <div>
      <Button type="button" variant="ghost" size="sm" onClick={onBack}>
        <ArrowLeft size={14} aria-hidden />
        {t('mail.back')}
      </Button>
    </div>
  )

  if (failed) {
    return (
      <div className="flex flex-col gap-3">
        {back}
        <p role="alert" className="text-sm text-destructive">
          {t('mail.loadFailed')}
        </p>
      </div>
    )
  }
  if (!mail) {
    return (
      <div className="flex flex-col gap-3">
        {back}
        <p className="text-sm text-muted-foreground" aria-busy="true">
          {t('view.loading')}
        </p>
      </div>
    )
  }

  const from = mail.from_address
    ? formatPerson({ name: mail.from_name, address: mail.from_address })
    : mail.from_name || t('view.unknownSender')
  const hasLayout = mail.html !== null
  const showLayout = hasLayout && view === 'layout'

  const toggleSeen = async () => {
    const seen = !mail.seen
    try {
      await setMailSeen(mail.id, seen)
      setMail((m) => (m ? { ...m, seen } : m))
      onSeen?.(mail.id, seen)
    } catch {
      toast.error(t('mail.seenFailed'))
    }
  }

  const setAlways = async (allowed: boolean) => {
    setSavingSender(true)
    try {
      await setSenderImages(mail.id, allowed)
      setMail((m) => (m ? { ...m, images_allowed: allowed } : m))
      if (allowed) setShowRemote(true)
    } catch {
      toast.error(t('mail.senderFailed'))
    } finally {
      setSavingSender(false)
    }
  }

  return (
    <article aria-labelledby={headingId} className="flex max-w-3xl flex-col gap-4">
      {back}
      <div className="flex items-start gap-2">
        <h2 id={headingId} className="min-w-0 flex-1 break-words text-xl font-semibold text-foreground">
          {mail.subject || t('view.noSubject')}
        </h2>
        {mail.folder === 'inbox' && (
          <Button type="button" variant="ghost" size="sm" className="shrink-0" onClick={() => void toggleSeen()}>
            {mail.seen ? <MailIcon size={14} aria-hidden /> : <MailOpen size={14} aria-hidden />}
            {mail.seen ? t('mail.markUnread') : t('mail.markRead')}
          </Button>
        )}
      </div>
      <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1 text-sm">
        <dt className="text-muted-foreground">{t('mail.from')}</dt>
        <dd className="break-words">{from}</dd>
        {mail.to.length > 0 && (
          <>
            <dt className="text-muted-foreground">{t('mail.to')}</dt>
            <dd className="break-words">{mail.to.map(formatPerson).join(', ')}</dd>
          </>
        )}
        {mail.cc.length > 0 && (
          <>
            <dt className="text-muted-foreground">{t('mail.cc')}</dt>
            <dd className="break-words">{mail.cc.map(formatPerson).join(', ')}</dd>
          </>
        )}
        {mail.date && (
          <>
            <dt className="text-muted-foreground">{t('mail.date')}</dt>
            <dd>
              <time dateTime={mail.date}>{formatDateTime(mail.date, { dateStyle: 'full', timeStyle: 'short' })}</time>
            </dd>
          </>
        )}
      </dl>
      {onWrite && (
        <div className="flex flex-wrap gap-1">
          {(['reply', 'reply_all', 'forward'] as const).map((kind) => (
            <Button
              key={kind}
              type="button"
              size="sm"
              variant="outline"
              onClick={() =>
                onWrite({
                  kind,
                  source_mail_id: mail.id,
                  subject: kind === 'forward' ? forwardSubject(mail.subject) : replySubject(mail.subject),
                  body: startingBody(kind, mail),
                })
              }
            >
              {kind === 'reply' ? (
                <Reply size={14} aria-hidden />
              ) : kind === 'reply_all' ? (
                <ReplyAll size={14} aria-hidden />
              ) : (
                <Forward size={14} aria-hidden />
              )}
              {t(`compose.${kind}`)}
            </Button>
          ))}
        </div>
      )}
      {hasLayout && (
        <Tabs value={view} onValueChange={(v) => setView(v as 'layout' | 'text')}>
          <TabsList aria-label={t('mail.viewMode')}>
            <TabsTrigger value="layout">{t('mail.layout')}</TabsTrigger>
            <TabsTrigger value="text">{t('mail.textOnly')}</TabsTrigger>
          </TabsList>
        </Tabs>
      )}
      {showLayout && mail.remote_images > 0 && !showRemote && (
        <div className="flex flex-col gap-2 rounded-md border border-border bg-muted/50 px-3 py-2 text-sm sm:flex-row sm:items-center">
          <span className="flex min-w-0 flex-1 items-start gap-2 text-muted-foreground">
            <ImageOff size={16} className="mt-0.5 shrink-0" aria-hidden />
            {t('mail.remoteBlocked')}
          </span>
          <span className="flex shrink-0 flex-wrap gap-2">
            <Button type="button" size="sm" variant="outline" onClick={() => setShowRemote(true)}>
              {t('mail.showImages')}
            </Button>
            {mail.from_address && (
              <Button type="button" size="sm" variant="ghost" disabled={savingSender} onClick={() => void setAlways(true)}>
                {t('mail.alwaysShow')}
              </Button>
            )}
          </span>
        </div>
      )}
      {showLayout && mail.remote_images > 0 && mail.images_allowed && (
        <p className="text-xs text-muted-foreground">
          {t('mail.alwaysShown')}{' '}
          <button
            type="button"
            className="underline underline-offset-2 hover:text-foreground disabled:opacity-50"
            disabled={savingSender}
            onClick={() => void setAlways(false)}
          >
            {t('mail.stopAlways')}
          </button>
        </p>
      )}
      {showLayout ? (
        <MailFrame mail={mail} showRemote={showRemote} />
      ) : (
        <>
          <p className="text-xs text-muted-foreground">{t('mail.plainText')}</p>
          {/* A text child, never markup: tags in a mail show as typed. */}
          <div className="whitespace-pre-wrap break-words text-sm leading-relaxed text-foreground">{mail.text}</div>
        </>
      )}
      {(showLayout ? mail.html_truncated : mail.text_truncated) && (
        <p className="rounded-md border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs">{t('mail.truncated')}</p>
      )}
      {mail.attachments.length > 0 && (
        <section aria-label={t('mail.attachments')} className="flex flex-col gap-2 border-t border-border pt-3">
          <h3 className="text-sm font-medium">{t('mail.attachments')}</h3>
          <ul className="flex flex-col gap-1 text-sm">
            {mail.attachments.map((a) => (
              <AttachmentRow key={a.index} mailId={mail.id} attachment={a} />
            ))}
          </ul>
          <p className="text-xs text-muted-foreground">{t('mail.attachmentsHint')}</p>
        </section>
      )}
    </article>
  )
}

/** Read from the mailbox on click: opens in a new tab (PDF, raster
 *  image) or saves. Anything else only ever saves. */
function AttachmentRow({ mailId, attachment: a }: { mailId: string; attachment: MailAttachment }) {
  const { t } = useTranslation('mail')
  const [busy, setBusy] = useState(false)
  const name = a.name || t('mail.unnamedAttachment')

  const fetchIt = async (): Promise<string | null> => {
    setBusy(true)
    try {
      return URL.createObjectURL(await getAttachment(mailId, a.index))
    } catch (err) {
      const code = mailErrorCode(err)
      toast.error(code ? t('mail.attachmentFailed', { error: mailErrorText(code) }) : t('mail.attachmentFailedUnknown'))
      return null
    } finally {
      setBusy(false)
    }
  }

  const open = async () => {
    // Opened now, while the click still counts: a tab opened after the
    // download would be blocked as a pop-up.
    const tab = window.open('', '_blank')
    const url = await fetchIt()
    if (!url) {
      tab?.close()
      return
    }
    if (tab) {
      tab.opener = null
      tab.location.href = url
      setTimeout(() => URL.revokeObjectURL(url), 60_000)
    } else {
      // No new tab (blocked, or the desktop app): save rather than
      // replace the application with the file.
      saveUrl(url)
    }
  }

  const saveUrl = (url: string) => {
    const link = document.createElement('a')
    link.href = url
    link.download = a.name || 'piece-jointe'
    document.body.appendChild(link)
    link.click()
    link.remove()
    setTimeout(() => URL.revokeObjectURL(url), 60_000)
  }

  const save = async () => {
    const url = await fetchIt()
    if (url) saveUrl(url)
  }

  return (
    <li className="flex min-w-0 flex-wrap items-center gap-2">
      <Paperclip size={14} className="shrink-0 text-muted-foreground" aria-hidden />
      <span className="min-w-0 flex-1 truncate">{name}</span>
      {a.size !== null && <span className="shrink-0 text-xs text-muted-foreground">{formatBytes(a.size)}</span>}
      {/* Copied before parts were located: readable after the next copy. */}
      {!a.readable && <span className="shrink-0 text-xs text-muted-foreground">{t('mail.attachmentPending')}</span>}
      {a.readable && (
        <span className="flex shrink-0 gap-1">
          {a.previewable && (
            <Button
              type="button"
              size="sm"
              variant="ghost"
              disabled={busy}
              aria-label={t('mail.openLabel', { name })}
              onClick={() => void open()}
            >
              <ExternalLink size={14} aria-hidden />
              {t('mail.open')}
            </Button>
          )}
          <Button
            type="button"
            size="sm"
            variant="ghost"
            disabled={busy}
            aria-label={t('mail.downloadLabel', { name })}
            onClick={() => void save()}
          >
            <Download size={14} aria-hidden />
            {t('mail.download')}
          </Button>
        </span>
      )}
    </li>
  )
}
