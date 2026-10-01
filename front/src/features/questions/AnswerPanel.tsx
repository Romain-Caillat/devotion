import { useEffect, useRef, useState, type FormEvent, type KeyboardEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { Loader2, Paperclip, RotateCcw, Square, X } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { useEgressText } from '@/features/assistant/useEgressText'
import { useIsMobile } from '@/hooks/use-is-mobile'
import { codeText } from '@/lib/errorMessages'
import { MAX_TASK_FILES } from '@/lib/assistant'
import { MAX_QUESTION_CHARS, type Citation } from '@/lib/questions'
import { TaskView } from '@/features/tasks/TaskView'
import type { Block } from '@/lib/types'
import { AnswerText } from './AnswerText'
import { PinToDashboard } from './PinToDashboard'
import { useAskSession, type Exchange } from './useAskSession'
import type { QuestionModelState } from './useQuestionModel'

interface AnswerPanelProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  /** A question to ask as soon as the panel opens (from the search palette). */
  initialQuestion?: string | null
  model: QuestionModelState
  /** Where "Épingler au tableau de bord" can pin. */
  dashboards: Block[]
  onOpenCitation: (c: Citation) => void
  onOpenSettings: () => void
}

/**
 * intelligence/answer-questions — the answer panel: the answer streams
 * in with links to the cited entries, pages and databases; a question
 * can be stopped, followed up, or pinned to a dashboard. Full screen on
 * a phone.
 *
 * intelligence/work-in-my-space — the same panel is the assistant: a
 * request for an action becomes a task, shown here as it runs (plan,
 * steps, what it waits for). Photos and files can be joined; a request
 * with files is a task.
 */
export function AnswerPanel({
  open,
  onOpenChange,
  initialQuestion,
  model,
  dashboards,
  onOpenCitation,
  onOpenSettings,
}: AnswerPanelProps) {
  const { t } = useTranslation(['questions', 'common', 'tasks'])
  const egressText = useEgressText()
  const isMobile = useIsMobile()
  const session = useAskSession()
  const [draft, setDraft] = useState('')
  const [files, setFiles] = useState<File[]>([])
  const [filesError, setFilesError] = useState<string | null>(null)
  const fileInputRef = useRef<HTMLInputElement>(null)
  const inputRef = useRef<HTMLTextAreaElement>(null)
  const endRef = useRef<HTMLDivElement>(null)
  const askedInitial = useRef<string | null>(null)
  const { ask } = session

  useEffect(() => {
    if (!open || !initialQuestion || askedInitial.current === initialQuestion) return
    askedInitial.current = initialQuestion
    void ask(initialQuestion)
  }, [open, initialQuestion, ask])
  useEffect(() => {
    if (!open) askedInitial.current = null
  }, [open])

  const last = session.exchanges[session.exchanges.length - 1]
  useEffect(() => {
    endRef.current?.scrollIntoView?.({ block: 'end' })
  }, [last?.text, last?.status, session.exchanges.length])

  const submit = (e?: FormEvent) => {
    e?.preventDefault()
    const q = draft.trim()
    if (!q || session.asking) return
    setDraft('')
    if (files.length > 0) {
      const joined = files
      setFiles([])
      void session.act(q, joined)
    } else {
      void ask(q)
    }
  }
  const addFiles = (picked: FileList | null) => {
    if (!picked) return
    const next = [...files, ...Array.from(picked)]
    setFilesError(next.length > MAX_TASK_FILES ? t('tasks:composer.tooMany', { max: MAX_TASK_FILES }) : null)
    setFiles(next.slice(0, MAX_TASK_FILES))
  }
  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault()
      submit()
    }
  }
  const openCitation = (c: Citation) => {
    onOpenChange(false)
    onOpenCitation(c)
  }
  const openSettings = () => {
    onOpenChange(false)
    onOpenSettings()
  }

  // The model the answers actually come from, else the chosen one.
  const egress = session.model?.egress ?? (model.kind === 'ready' ? model.model.egress : null)
  const empty = session.exchanges.length === 0

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        className="flex max-h-[85vh] flex-col gap-3 sm:max-w-2xl max-sm:top-0 max-sm:left-0 max-sm:h-dvh max-sm:max-h-none max-sm:max-w-none max-sm:translate-x-0 max-sm:translate-y-0 max-sm:rounded-none"
        style={
          isMobile
            ? {
                paddingTop: 'calc(env(safe-area-inset-top) + 1rem)',
                paddingBottom: 'calc(env(safe-area-inset-bottom) + 1rem)',
              }
            : undefined
        }
      >
        <DialogHeader>
          <DialogTitle>{t('panel.title')}</DialogTitle>
          <DialogDescription className="text-xs">{t('panel.intro')}</DialogDescription>
        </DialogHeader>

        <div className="min-h-0 flex-1 overflow-y-auto" aria-live="polite">
          {model.kind === 'none' && empty && <NotConfigured onOpenSettings={openSettings} />}
          <ol className="flex flex-col gap-4">
            {session.exchanges.map((ex, i) => (
              <li key={i} className="flex flex-col gap-1.5">
                <p className="text-sm font-medium">{ex.question}</p>
                {ex.files && ex.files.length > 0 && (
                  <p className="text-xs text-muted-foreground">
                    {t('tasks:task.attachments', { names: ex.files.join(', ') })}
                  </p>
                )}
                <ExchangeBody
                  exchange={ex}
                  dashboards={dashboards}
                  onOpenCitation={openCitation}
                  onOpenSettings={openSettings}
                />
              </li>
            ))}
          </ol>
          <div ref={endRef} />
        </div>

        <form onSubmit={submit} className="flex flex-col gap-1">
          {files.length > 0 && (
            <ul className="flex flex-wrap gap-1 text-xs">
              {files.map((f, i) => (
                <li key={`${f.name}-${i}`} className="inline-flex items-center gap-1 rounded border border-border px-1.5">
                  <span className="max-w-40 truncate">{f.name}</span>
                  <button
                    type="button"
                    aria-label={t('tasks:composer.remove', { name: f.name })}
                    onClick={() => setFiles((list) => list.filter((_, j) => j !== i))}
                    className="rounded hover:bg-muted focus:outline-none focus-visible:ring-1 focus-visible:ring-ring"
                  >
                    <X size={11} aria-hidden />
                  </button>
                </li>
              ))}
            </ul>
          )}
          {filesError && (
            <p role="alert" className="text-xs text-destructive">
              {filesError}
            </p>
          )}
          <div className="flex items-end gap-2">
            <input
              ref={fileInputRef}
              type="file"
              multiple
              hidden
              accept="image/jpeg,image/png,image/webp,image/gif,application/pdf,.txt,.csv,.tsv,.md"
              onChange={(e) => {
                addFiles(e.target.files)
                e.target.value = ''
              }}
            />
            <Button
              type="button"
              variant="ghost"
              size="icon"
              aria-label={t('tasks:composer.attach')}
              title={t('tasks:composer.attach')}
              disabled={session.asking}
              onClick={() => fileInputRef.current?.click()}
              className="pointer-coarse:min-h-11"
            >
              <Paperclip size={14} aria-hidden />
            </Button>
            <textarea
              ref={inputRef}
              autoFocus
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={onKeyDown}
              rows={2}
              maxLength={MAX_QUESTION_CHARS}
              aria-label={t('panel.inputLabel')}
              placeholder={empty ? t('panel.placeholder') : t('panel.followUp')}
              className="min-h-11 flex-1 resize-none rounded-md border border-input bg-background px-2 py-1.5 text-sm focus:outline-none focus:ring-1 focus:ring-ring"
            />
            {session.asking ? (
              <Button type="button" variant="outline" onClick={session.stop} className="pointer-coarse:min-h-11">
                <Square size={14} aria-hidden />
                {t('panel.stop')}
              </Button>
            ) : (
              <Button type="submit" disabled={!draft.trim()} className="pointer-coarse:min-h-11">
                {t('panel.send')}
              </Button>
            )}
          </div>
          <div className="flex items-center justify-between gap-2 text-[11px] text-muted-foreground">
            <span className="truncate">{egress ? egressText(egress) : ''}</span>
            {!empty && !session.asking && (
              <button
                type="button"
                onClick={() => {
                  session.reset()
                  inputRef.current?.focus()
                }}
                className="inline-flex items-center gap-1 hover:text-foreground focus:outline-none focus-visible:ring-1 focus-visible:ring-ring pointer-coarse:min-h-11"
              >
                <RotateCcw size={11} aria-hidden />
                {t('panel.newConversation')}
              </button>
            )}
          </div>
        </form>
      </DialogContent>
    </Dialog>
  )
}

function NotConfigured({ onOpenSettings }: { onOpenSettings: () => void }) {
  const { t } = useTranslation('questions')
  return (
    <div className="flex flex-col items-start gap-2 rounded-md border border-border p-3 text-sm" role="status">
      <p>{t('panel.notConfigured')}</p>
      <Button type="button" variant="outline" size="sm" onClick={onOpenSettings} className="pointer-coarse:min-h-11">
        {t('panel.notConfiguredAction')}
      </Button>
    </div>
  )
}

function ExchangeBody({
  exchange: ex,
  dashboards,
  onOpenCitation,
  onOpenSettings,
}: {
  exchange: Exchange
  dashboards: Block[]
  onOpenCitation: (c: Citation) => void
  onOpenSettings: () => void
}) {
  const { t } = useTranslation('questions')
  if (ex.status === 'notConfigured') return <NotConfigured onOpenSettings={onOpenSettings} />
  if (ex.status === 'task' && ex.task) {
    return (
      <TaskView
        taskId={ex.task.id}
        initial={ex.task}
        showRequest={false}
        onOpenLink={(l) => onOpenCitation({ id: l.id, title: l.title, kind: l.kind, databaseId: l.databaseId })}
      />
    )
  }
  const pending = ex.status === 'asking'
  const reason = ex.code ? codeText(ex.code, ex.params) : null
  return (
    <div className="flex flex-col gap-1.5">
      {ex.text.trim() !== '' && (
        <AnswerText text={ex.text} citations={ex.citations} pending={pending} onOpen={onOpenCitation} />
      )}
      {pending && (
        <p className="inline-flex items-center gap-1.5 text-xs text-muted-foreground">
          <Loader2 size={12} aria-hidden className="animate-spin" />
          {ex.text ? t('panel.writing') : t('panel.searching')}
        </p>
      )}
      {ex.status === 'answered' && ex.text.trim() === '' && (
        <p className="text-sm text-muted-foreground">{t('panel.empty')}</p>
      )}
      {ex.status === 'answered' && ex.stop === 'round_cap' && (
        <p className="text-xs text-muted-foreground">{t('panel.roundCap')}</p>
      )}
      {ex.status === 'stopped' && <p className="text-xs text-muted-foreground">{t('panel.stopped')}</p>}
      {ex.status === 'failed' && (
        <p className="text-sm text-destructive" role="alert">
          {reason ? t('panel.failed', { reason }) : t('panel.failedGeneric')}
        </p>
      )}
      {ex.status === 'answered' && ex.text.trim() !== '' && (
        <div>
          <PinToDashboard question={ex.question} dashboards={dashboards} />
        </div>
      )}
    </div>
  )
}
