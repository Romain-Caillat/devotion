import { useCallback, useEffect, useId, useRef, useState } from 'react'
import { useLocation, useNavigate, useParams } from 'react-router'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { ArrowLeft, Mail as MailIcon, Paperclip } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { useIsMobile } from '@/hooks/use-is-mobile'
import { errorText } from '@/features/settings/errorText'
import { formatBytes, formatDateTime } from '@/lib/format'
import {
  getMail,
  listMailboxes,
  listMails,
  type Mail,
  type Mailbox,
  type MailFolder,
  type MailSummary,
} from '@/lib/mail'
import { formatListDate, formatPerson, shortPerson } from './mailText'

interface Page {
  items: MailSummary[]
  next: string | null
}

/**
 * capture/sync-mailboxes — the Mails screen: the person's copied mails,
 * newest first, inbox or sent, from one mailbox or all of them. A mail
 * opens as plain text: the server keeps no HTML, and the text is
 * rendered as a React text child (never as markup), so a subject or a
 * body holding tags or scripts reads as what it is. Links are not made
 * clickable and nothing is fetched from the mail (no remote image).
 * Attachments are listed by name and size only.
 *
 * Phone: the list, then the mail (Back returns to the list). Wider: both
 * side by side. Nothing here is kept for offline use.
 */
export function MailView() {
  const { t } = useTranslation('mail')
  const { id: openId } = useParams<{ id?: string }>()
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
    listMails({ mailboxId, folder })
      .then((p) => {
        if (generation.current === current) setPage({ items: p.items, next: p.next_before })
      })
      .catch(() => {
        if (generation.current === current) setListFailed(true)
      })
  }, [hasMailboxes, mailboxId, folder])

  const loadMore = async () => {
    if (!page?.next || loadingMore) return
    const current = generation.current
    setLoadingMore(true)
    try {
      const next = await listMails({ mailboxId, folder, before: page.next })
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

  // Phone: the open mail takes the whole screen.
  if (isMobile && openId) {
    return (
      <div className="relative flex min-w-0 flex-1 flex-col overflow-y-auto px-4 py-4">
        <MailReader id={openId} onBack={backToList} />
      </div>
    )
  }

  const list = (
    <div className="flex min-h-0 flex-col">
      <div className="flex flex-col gap-3 border-b border-border px-4 pb-3 pt-6 md:pt-8">
        {title}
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
          <p className="px-4 py-6 text-sm text-muted-foreground">{t('view.emptyFolder')}</p>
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
        {openId ? (
          <MailReader id={openId} />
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
        <span className="min-w-0 flex-1 truncate text-sm font-medium">{who}</span>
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
      <span className="truncate text-sm">{m.subject || t('view.noSubject')}</span>
      {m.snippet && <span className="line-clamp-2 text-xs text-muted-foreground">{m.snippet}</span>}
    </button>
  )
}

/** One mail, as plain text. `onBack` adds the phone's way back to the list. */
function MailReader({ id, onBack }: { id: string; onBack?: () => void }) {
  const { t } = useTranslation('mail')
  const headingId = useId()
  const [mail, setMail] = useState<Mail | null>(null)
  const [failed, setFailed] = useState(false)

  useEffect(() => {
    let cancelled = false
    setMail(null)
    setFailed(false)
    getMail(id)
      .then((m) => !cancelled && setMail(m))
      .catch(() => !cancelled && setFailed(true))
    return () => {
      cancelled = true
    }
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

  return (
    <article aria-labelledby={headingId} className="flex max-w-3xl flex-col gap-4">
      {back}
      <h2 id={headingId} className="break-words text-xl font-semibold text-foreground">
        {mail.subject || t('view.noSubject')}
      </h2>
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
      <p className="text-xs text-muted-foreground">{t('mail.plainText')}</p>
      {/* A text child, never markup: tags in a mail show as typed. */}
      <div className="whitespace-pre-wrap break-words text-sm leading-relaxed text-foreground">{mail.text}</div>
      {mail.text_truncated && (
        <p className="rounded-md border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs">{t('mail.truncated')}</p>
      )}
      {mail.attachments.length > 0 && (
        <section aria-label={t('mail.attachments')} className="flex flex-col gap-2 border-t border-border pt-3">
          <h3 className="text-sm font-medium">{t('mail.attachments')}</h3>
          <ul className="flex flex-col gap-1 text-sm">
            {mail.attachments.map((a, i) => (
              <li key={i} className="flex min-w-0 items-center gap-2">
                <Paperclip size={14} className="shrink-0 text-muted-foreground" aria-hidden />
                <span className="min-w-0 flex-1 truncate">{a.name || t('mail.unnamedAttachment')}</span>
                {a.size !== null && <span className="shrink-0 text-xs text-muted-foreground">{formatBytes(a.size)}</span>}
              </li>
            ))}
          </ul>
          <p className="text-xs text-muted-foreground">{t('mail.attachmentsHint')}</p>
        </section>
      )}
    </article>
  )
}
