import { useCallback, useEffect, useId, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { ArrowLeft, Paperclip, Send, Trash2, X } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { formatBytes } from '@/lib/format'
import {
  addDraftFile,
  ATTACHMENTS_MAX,
  cancelSend,
  deleteDraft,
  getDraft,
  knownPeople,
  listMailboxes,
  mailErrorCode,
  MAILS_CHANGED_EVENT,
  removeDraftFile,
  saveDraft,
  sendDraft,
  type Draft,
  type DraftEdit,
  type Mailbox,
  type MailPerson,
} from '@/lib/mail'
import { ApiError } from '@/lib/api'
import { i18n } from '@/i18n'
import { parsePerson } from './compose'
import { mailErrorText, shortPerson } from './mailText'

/**
 * capture/send-mails — writing a mail. Saved as a draft in Devotion as
 * it is typed (never in the mailbox). "Envoyer" leaves in ten seconds,
 * with "Annuler" until then; while it waits or sends, nothing can be
 * changed. A mail whose sending lost its answer may have left: the
 * person is told to check before sending again.
 */

const SAVE_DELAY_MS = 800
const POLL_MS = 1000

function edit(d: Draft): DraftEdit {
  return {
    mailbox_id: d.mailbox_id,
    to: d.to,
    cc: d.cc,
    bcc: d.bcc,
    subject: d.subject,
    body: d.body,
    forward: d.forward.map((p) => p.index),
  }
}

function errorMessage(err: unknown): string {
  const code = mailErrorCode(err)
  if (code) return mailErrorText(code)
  if (err instanceof ApiError && err.code === 'MAIL_INVALID_RECIPIENT') {
    return i18n.t('mail:compose.invalidRecipient', { address: String(err.params?.address ?? '') })
  }
  if (err instanceof ApiError && err.code === 'MAIL_NO_RECIPIENT') return i18n.t('mail:compose.noRecipient')
  if (err instanceof ApiError && err.code === 'MAIL_ATTACHMENTS_TOO_LARGE') return i18n.t('mail:compose.tooLarge')
  return i18n.t('mail:compose.failed')
}

export function MailComposer({ draftId, onClose }: { draftId: string; onClose: (sent: boolean) => void }) {
  const { t } = useTranslation('mail')
  const formId = useId()
  const [draft, setDraft] = useState<Draft | null>(null)
  const [mailboxes, setMailboxes] = useState<Mailbox[]>([])
  const [form, setForm] = useState<DraftEdit | null>(null)
  const [failed, setFailed] = useState(false)
  const [saving, setSaving] = useState<'idle' | 'saving' | 'saved' | 'error'>('idle')
  const [showCc, setShowCc] = useState(false)
  const [showBcc, setShowBcc] = useState(false)
  const [uploading, setUploading] = useState(false)
  const [now, setNow] = useState(() => Date.now())
  const dirty = useRef(false)
  const fileInput = useRef<HTMLInputElement>(null)

  useEffect(() => {
    let cancelled = false
    Promise.all([getDraft(draftId), listMailboxes()])
      .then(([d, boxes]) => {
        if (cancelled) return
        setDraft(d)
        setForm(edit(d))
        setMailboxes(boxes)
        setShowCc(d.cc.length > 0)
        setShowBcc(d.bcc.length > 0)
      })
      .catch(() => !cancelled && setFailed(true))
    return () => {
      cancelled = true
    }
  }, [draftId])

  const busy = draft?.status === 'queued' || draft?.status === 'sending'

  const save = useCallback(
    async (next: DraftEdit): Promise<boolean> => {
      setSaving('saving')
      try {
        const d = await saveDraft(draftId, next)
        dirty.current = false
        setDraft(d)
        setSaving('saved')
        return true
      } catch (err) {
        setSaving('error')
        toast.error(errorMessage(err))
        return false
      }
    },
    [draftId],
  )

  // Saved a moment after the last change.
  useEffect(() => {
    if (!form || !dirty.current || busy) return
    const timer = setTimeout(() => void save(form), SAVE_DELAY_MS)
    return () => clearTimeout(timer)
  }, [form, busy, save])

  // While it waits or sends: follow it until it is gone (sent) or back.
  useEffect(() => {
    if (!busy) return
    const timer = setInterval(() => {
      setNow(Date.now())
      getDraft(draftId)
        .then((d) => {
          setDraft(d)
          if (d.status === 'failed' || d.status === 'unknown') setForm(edit(d))
        })
        .catch((err) => {
          if (err instanceof ApiError && err.status === 404) {
            clearInterval(timer)
            window.dispatchEvent(new Event(MAILS_CHANGED_EVENT))
            toast.success(t('compose.sent'))
            onClose(true)
          }
        })
    }, POLL_MS)
    return () => clearInterval(timer)
  }, [busy, draftId, onClose, t])

  if (failed) {
    return (
      <p role="alert" className="text-sm text-destructive">
        {t('compose.loadFailed')}
      </p>
    )
  }
  if (!draft || !form) {
    return (
      <p className="text-sm text-muted-foreground" aria-busy="true">
        {t('view.loading')}
      </p>
    )
  }

  const change = (patch: Partial<DraftEdit>) => {
    dirty.current = true
    setSaving('idle')
    setForm((f) => (f ? { ...f, ...patch } : f))
  }

  const mailbox = mailboxes.find((m) => m.id === form.mailbox_id)
  const canSend = !!mailbox?.smtp
  const attached =
    draft.files.reduce((n, f) => n + f.size, 0) +
    draft.forward.filter((p) => form.forward.includes(p.index)).reduce((n, p) => n + (p.size ?? 0), 0)

  const send = async () => {
    if (form.to.length + form.cc.length + form.bcc.length === 0) {
      toast.error(t('compose.noRecipient'))
      return
    }
    if (!(await save(form))) return
    try {
      setDraft(await sendDraft(draftId))
      setNow(Date.now())
    } catch (err) {
      toast.error(errorMessage(err))
    }
  }

  const undo = async () => {
    try {
      const d = await cancelSend(draftId)
      setDraft(d)
      setForm(edit(d))
      toast(t('compose.undone'))
    } catch (err) {
      toast.error(err instanceof ApiError && err.code === 'MAIL_SEND_TOO_LATE' ? t('compose.tooLate') : t('compose.failed'))
    }
  }

  const discard = async () => {
    try {
      await deleteDraft(draftId)
      onClose(false)
    } catch (err) {
      toast.error(errorMessage(err))
    }
  }

  const attach = async (files: FileList | null) => {
    if (!files?.length) return
    setUploading(true)
    let total = attached
    try {
      for (const file of Array.from(files)) {
        if (total + file.size > ATTACHMENTS_MAX) {
          toast.error(t('compose.tooLarge'))
          break
        }
        const added = await addDraftFile(draftId, file)
        total += added.size
        setDraft((d) => (d ? { ...d, files: [...d.files, added] } : d))
      }
    } catch (err) {
      toast.error(errorMessage(err))
    } finally {
      setUploading(false)
      if (fileInput.current) fileInput.current.value = ''
    }
  }

  const detach = async (fileId: string) => {
    try {
      await removeDraftFile(draftId, fileId)
      setDraft((d) => (d ? { ...d, files: d.files.filter((f) => f.id !== fileId) } : d))
    } catch (err) {
      toast.error(errorMessage(err))
    }
  }

  const leftIn = draft.send_after ? Math.max(0, Math.ceil((Date.parse(draft.send_after) - now) / 1000)) : 0
  const title =
    draft.kind === 'new' ? t('compose.titleNew') : draft.kind === 'forward' ? t('compose.titleForward') : t('compose.titleReply')

  return (
    <form
      id={formId}
      aria-label={title}
      className="flex max-w-3xl flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault()
        void send()
      }}
    >
      <div className="flex items-center gap-2">
        <Button type="button" variant="ghost" size="sm" onClick={() => onClose(false)}>
          <ArrowLeft size={14} aria-hidden />
          {t('compose.close')}
        </Button>
        <h2 className="min-w-0 flex-1 truncate text-lg font-semibold">{title}</h2>
        <span className="shrink-0 text-xs text-muted-foreground" aria-live="polite">
          {saving === 'saving' ? t('compose.saving') : saving === 'saved' ? t('compose.saved') : ''}
        </span>
      </div>

      <fieldset disabled={busy} className="flex flex-col gap-2 disabled:opacity-70">
        <label className="grid grid-cols-[4rem_minmax(0,1fr)] items-center gap-2 text-sm">
          <span className="text-muted-foreground">{t('mail.from')}</span>
          {mailboxes.length > 1 ? (
            <select
              value={form.mailbox_id}
              onChange={(e) => change({ mailbox_id: e.target.value })}
              className="min-w-0 rounded-md border border-input bg-background px-2 py-1 text-sm pointer-coarse:min-h-11"
            >
              {mailboxes.map((m) => (
                <option key={m.id} value={m.id}>
                  {m.address}
                </option>
              ))}
            </select>
          ) : (
            <span className="truncate">{mailbox?.address}</span>
          )}
        </label>
        <RecipientField label={t('mail.to')} people={form.to} onChange={(to) => change({ to })} />
        {showCc && <RecipientField label={t('mail.cc')} people={form.cc} onChange={(cc) => change({ cc })} />}
        {showBcc && <RecipientField label={t('compose.bcc')} people={form.bcc} onChange={(bcc) => change({ bcc })} />}
        {(!showCc || !showBcc) && (
          <div className="flex gap-2 pl-[4.5rem] text-xs">
            {!showCc && (
              <button type="button" className="text-muted-foreground underline-offset-2 hover:underline" onClick={() => setShowCc(true)}>
                {t('compose.addCc')}
              </button>
            )}
            {!showBcc && (
              <button type="button" className="text-muted-foreground underline-offset-2 hover:underline" onClick={() => setShowBcc(true)}>
                {t('compose.addBcc')}
              </button>
            )}
          </div>
        )}
        <label className="grid grid-cols-[4rem_minmax(0,1fr)] items-center gap-2 text-sm">
          <span className="text-muted-foreground">{t('compose.subject')}</span>
          <input
            value={form.subject}
            onChange={(e) => change({ subject: e.target.value })}
            className="min-w-0 rounded-md border border-input bg-background px-2 py-1 text-sm focus:outline-none focus:ring-1 focus:ring-ring pointer-coarse:min-h-11"
          />
        </label>
        <label className="sr-only" htmlFor={`${formId}-body`}>
          {t('compose.body')}
        </label>
        <textarea
          id={`${formId}-body`}
          value={form.body}
          onChange={(e) => change({ body: e.target.value })}
          rows={14}
          className="min-h-48 w-full resize-y rounded-md border border-input bg-background p-3 text-sm leading-relaxed focus:outline-none focus:ring-1 focus:ring-ring"
        />
        {(draft.files.length > 0 || draft.forward.length > 0) && (
          <ul aria-label={t('mail.attachments')} className="flex flex-col gap-1 text-sm">
            {draft.forward
              .filter((p) => form.forward.includes(p.index))
              .map((p) => (
                <li key={`f${p.index}`} className="flex min-w-0 items-center gap-2">
                  <Paperclip size={14} className="shrink-0 text-muted-foreground" aria-hidden />
                  <span className="min-w-0 flex-1 truncate">{p.name || t('mail.unnamedAttachment')}</span>
                  {p.size !== null && <span className="shrink-0 text-xs text-muted-foreground">{formatBytes(p.size)}</span>}
                  <Button
                    type="button"
                    size="sm"
                    variant="ghost"
                    aria-label={t('compose.removeAttachment', { name: p.name ?? '' })}
                    onClick={() => change({ forward: form.forward.filter((i) => i !== p.index) })}
                  >
                    <X size={14} aria-hidden />
                  </Button>
                </li>
              ))}
            {draft.files.map((f) => (
              <li key={f.id} className="flex min-w-0 items-center gap-2">
                <Paperclip size={14} className="shrink-0 text-muted-foreground" aria-hidden />
                <span className="min-w-0 flex-1 truncate">{f.name}</span>
                <span className="shrink-0 text-xs text-muted-foreground">{formatBytes(f.size)}</span>
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  aria-label={t('compose.removeAttachment', { name: f.name })}
                  onClick={() => void detach(f.id)}
                >
                  <X size={14} aria-hidden />
                </Button>
              </li>
            ))}
          </ul>
        )}
      </fieldset>

      {draft.status === 'failed' && draft.last_error && (
        <p role="alert" className="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-sm">
          {t('compose.notSent', { error: mailErrorText(draft.last_error) })}
        </p>
      )}
      {draft.status === 'unknown' && (
        <p role="alert" className="rounded-md border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-sm">
          {t('compose.maybeSent')}
        </p>
      )}
      {!canSend && mailbox && (
        <p className="rounded-md border border-border bg-muted/50 px-3 py-2 text-sm text-muted-foreground">
          {t('compose.notConfigured', { address: mailbox.address })}
        </p>
      )}

      {busy ? (
        <div role="status" className="flex items-center gap-3 rounded-md border border-border bg-muted/50 px-3 py-2 text-sm">
          <span className="flex-1">
            {draft.status === 'sending' ? t('compose.sending') : t('compose.leavingIn', { count: leftIn })}
          </span>
          {draft.status === 'queued' && (
            <Button type="button" size="sm" variant="outline" onClick={() => void undo()}>
              {t('compose.undo')}
            </Button>
          )}
        </div>
      ) : (
        <div className="flex flex-wrap items-center gap-2">
          <Button type="submit" disabled={!canSend || uploading}>
            <Send size={14} aria-hidden />
            {draft.status === 'unknown' ? t('compose.sendAnyway') : t('compose.send')}
          </Button>
          <input
            ref={fileInput}
            type="file"
            multiple
            className="sr-only"
            tabIndex={-1}
            aria-hidden
            onChange={(e) => void attach(e.target.files)}
          />
          <Button type="button" variant="outline" disabled={uploading} onClick={() => fileInput.current?.click()}>
            <Paperclip size={14} aria-hidden />
            {uploading ? t('compose.attaching') : t('compose.attach')}
          </Button>
          <span className="flex-1" />
          <Button type="button" variant="ghost" onClick={() => void discard()}>
            <Trash2 size={14} aria-hidden />
            {t('compose.discard')}
          </Button>
        </div>
      )}
    </form>
  )
}

/** Addresses as chips; typed text becomes one on Enter, comma or leaving
 *  the field; people already written to are suggested. */
function RecipientField({
  label,
  people,
  onChange,
}: {
  label: string
  people: MailPerson[]
  onChange: (people: MailPerson[]) => void
}) {
  const { t } = useTranslation('mail')
  const inputId = useId()
  const listId = useId()
  const [typed, setTyped] = useState('')
  const [suggestions, setSuggestions] = useState<MailPerson[]>([])
  const [invalid, setInvalid] = useState(false)

  useEffect(() => {
    const q = typed.trim()
    if (q.length < 2) {
      setSuggestions([])
      return
    }
    let cancelled = false
    const timer = setTimeout(() => {
      knownPeople(q)
        .then((list) => !cancelled && setSuggestions(list.filter((p) => !people.some((x) => x.address.toLowerCase() === p.address.toLowerCase()))))
        .catch(() => {})
    }, 200)
    return () => {
      cancelled = true
      clearTimeout(timer)
    }
  }, [typed, people])

  const add = (p: MailPerson) => {
    if (!people.some((x) => x.address.toLowerCase() === p.address.toLowerCase())) onChange([...people, p])
    setTyped('')
    setSuggestions([])
    setInvalid(false)
  }

  const commit = () => {
    if (!typed.trim()) return
    const p = parsePerson(typed)
    if (p) add(p)
    else setInvalid(true)
  }

  return (
    <div className="grid grid-cols-[4rem_minmax(0,1fr)] items-start gap-2 text-sm">
      <label htmlFor={inputId} className="pt-1.5 text-muted-foreground">
        {label}
      </label>
      <div className="relative">
        <div
          className={`flex min-w-0 flex-wrap items-center gap-1 rounded-md border bg-background px-1.5 py-1 ${
            invalid ? 'border-destructive' : 'border-input'
          }`}
        >
          {people.map((p) => (
            <span key={p.address} className="flex max-w-full items-center gap-1 rounded bg-muted px-1.5 py-0.5 text-xs">
              <span className="truncate" title={p.address}>
                {shortPerson(p)}
              </span>
              <button
                type="button"
                aria-label={t('compose.removeRecipient', { name: shortPerson(p) })}
                className="shrink-0 text-muted-foreground hover:text-foreground"
                onClick={() => onChange(people.filter((x) => x !== p))}
              >
                <X size={12} aria-hidden />
              </button>
            </span>
          ))}
          <input
            id={inputId}
            value={typed}
            role="combobox"
            aria-expanded={suggestions.length > 0}
            aria-controls={listId}
            aria-invalid={invalid || undefined}
            onChange={(e) => {
              setInvalid(false)
              const v = e.target.value
              if (/[,;]$/.test(v)) {
                setTyped(v)
                const p = parsePerson(v)
                if (p) add(p)
                else setInvalid(true)
              } else setTyped(v)
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault()
                if (suggestions[0] && !parsePerson(typed)) add(suggestions[0])
                else commit()
              } else if (e.key === 'Backspace' && !typed && people.length) {
                onChange(people.slice(0, -1))
              }
            }}
            onBlur={() => commit()}
            className="min-w-32 flex-1 bg-transparent px-1 py-0.5 text-sm focus:outline-none pointer-coarse:min-h-9"
          />
        </div>
        {invalid && <p className="mt-1 text-xs text-destructive">{t('compose.badAddress')}</p>}
        {suggestions.length > 0 && (
          <ul
            id={listId}
            role="listbox"
            className="absolute z-20 mt-1 max-h-56 w-full overflow-y-auto rounded-md border border-border bg-popover py-1 text-sm shadow-md"
          >
            {suggestions.map((p) => (
              <li key={p.address} role="option" aria-selected={false}>
                <button
                  type="button"
                  className="flex w-full min-w-0 flex-col px-3 py-1.5 text-left hover:bg-muted"
                  onMouseDown={(e) => {
                    e.preventDefault()
                    add(p)
                  }}
                >
                  {p.name && <span className="truncate">{p.name}</span>}
                  <span className="truncate text-xs text-muted-foreground">{p.address}</span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  )
}
