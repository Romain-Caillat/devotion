import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Check, CircleAlert, CircleSlash, Database, FileText, Hourglass, LayoutDashboard, Loader2, Rows3 } from 'lucide-react'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import { useEgressText } from '@/features/assistant/useEgressText'
import { apiErrorMessage, codeText } from '@/lib/errorMessages'
import type { Task, TaskLink, TaskPending, TaskStep, UndoReport, ValidationItem } from '@/lib/assistant'
import { formatDate, formatDateTime } from '@/lib/format'
import { ReviewTable } from './ReviewTable'
import { WidgetChangeLine } from './WidgetChangeLine'
import { useTask } from './useTask'

const LINK_ICONS = { entry: Rows3, page: FileText, database: Database, dashboard: LayoutDashboard } as const

const KNOWN_TOOLS = new Set([
  'list_databases',
  'search',
  'search_titles',
  'read_entries',
  'read_block',
  'create_database',
  'add_columns',
  'create_entries',
  'update_entries',
  'create_page',
  'create_view',
  'add_images',
  'add_files',
  'deposit',
  'create_dashboard',
  'update_dashboard',
])

/**
 * intelligence/work-in-my-space — one task: its plan, each step with
 * links to what it read, created or changed, and what it waits for
 * (an approval, a review). Stop, retry, undo everything.
 */
export function TaskView({
  taskId,
  initial,
  onOpenLink,
  showRequest = true,
}: {
  taskId: string
  initial?: Task | null
  onOpenLink: (link: TaskLink) => void
  /** `false` where the request is already shown above (the ask panel). */
  showRequest?: boolean
}) {
  const { t } = useTranslation('tasks')
  const egressText = useEgressText()
  const state = useTask(taskId, initial)
  const [error, setError] = useState<string | null>(null)
  const [confirmUndo, setConfirmUndo] = useState(false)
  const { task } = state

  if (!task) {
    return state.loadError ? (
      <div className="flex flex-col items-start gap-2 text-sm">
        <p role="alert" className="text-destructive">
          {t('screen.loadFailed')}
        </p>
        <Button size="sm" variant="outline" onClick={() => void state.reload()}>
          {t('screen.retry')}
        </Button>
      </div>
    ) : (
      <Loader2 size={14} className="animate-spin text-muted-foreground" aria-hidden />
    )
  }

  const run = async (action: () => Promise<void>) => {
    setError(null)
    try {
      await action()
    } catch (e) {
      setError(apiErrorMessage(e, 'tasks') ?? t('task.actionFailed'))
      // A stale screen (answered elsewhere) shows where the task is.
      void state.reload()
    }
  }

  // An agent drives its task itself: Devotion's model never resumes it.
  const resumable =
    task.driver !== 'agent' &&
    (task.status === 'interrupted' || task.status === 'paused' || task.status === 'failed')
  const stoppable = task.status === 'running' || task.status === 'waiting'

  return (
    <article className="flex flex-col gap-3 text-sm" aria-label={t('task.label')}>
      <header className="flex flex-col gap-0.5">
        {showRequest && <p className="whitespace-pre-wrap font-medium">{task.request}</p>}
        <p className="text-xs text-muted-foreground">
          {t(`status.${task.status}`)}
          {' · '}
          {t('screen.startedAt', { when: formatDateTime(task.createdAt) })}
          {task.model && (
            <>
              {' · '}
              {task.driver === 'agent'
                ? t('task.agent', { label: task.model.label })
                : t('task.model', { label: task.model.label, egress: egressText(task.model.egress) })}
            </>
          )}
        </p>
        {showRequest && task.attachments.length > 0 && (
          <p className="text-xs text-muted-foreground">
            {t('task.attachments', { names: task.attachments.map((a) => a.name).join(', ') })}
          </p>
        )}
      </header>

      {task.plan.length > 0 && (
        <section aria-label={t('task.plan')}>
          <h4 className="text-xs font-medium uppercase text-muted-foreground">{t('task.plan')}</h4>
          <ol className="ml-4 list-decimal">
            {task.plan.map((p, i) => (
              <li key={i}>{p}</li>
            ))}
          </ol>
        </section>
      )}

      {task.steps.length > 0 && (
        <section aria-label={t('task.steps')}>
          <h4 className="text-xs font-medium uppercase text-muted-foreground">{t('task.steps')}</h4>
          <ol className="flex flex-col gap-1.5">
            {task.steps.map((s, i) => (
              <StepLine key={i} step={s} onOpenLink={onOpenLink} />
            ))}
          </ol>
        </section>
      )}

      {task.status === 'waiting' && task.pending && (
        <PendingPanel
          key={task.pending.callId}
          pending={task.pending}
          busy={state.busy}
          error={error}
          onApprove={() => void run(() => state.approve(task.pending!.callId))}
          onDecline={() => void run(() => state.decline(task.pending!.callId))}
          onCreate={(rows) => void run(() => state.create(task.pending!.callId, rows))}
        />
      )}

      <StatusLine task={task} />
      {task.undoReport && <UndoLines report={task.undoReport} />}
      {error && task.status !== 'waiting' && (
        <p role="alert" className="text-destructive">
          {error}
        </p>
      )}

      <div className="flex flex-wrap gap-2">
        {stoppable && (
          <Button type="button" size="sm" variant="outline" disabled={state.busy} onClick={() => void run(state.stop)}>
            {t('task.stop')}
          </Button>
        )}
        {resumable && (
          <Button type="button" size="sm" disabled={state.busy} onClick={() => void run(state.retry)}>
            {t('task.retry')}
          </Button>
        )}
        {task.canUndo && task.status !== 'running' && (
          <Button type="button" size="sm" variant="outline" disabled={state.busy} onClick={() => setConfirmUndo(true)}>
            {t('task.undo')}
          </Button>
        )}
      </div>

      <AlertDialog open={confirmUndo} onOpenChange={setConfirmUndo}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t('task.undoTitle')}</AlertDialogTitle>
            <AlertDialogDescription>{t('task.undoDescription')}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t('validation.decline')}</AlertDialogCancel>
            <AlertDialogAction
              onClick={() => {
                setConfirmUndo(false)
                void run(state.undo)
              }}
            >
              {t('task.undoConfirm')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </article>
  )
}

function StatusLine({ task }: { task: Task }) {
  const { t } = useTranslation('tasks')
  switch (task.status) {
    case 'running':
      return (
        <p className="inline-flex items-center gap-1.5 text-xs text-muted-foreground" role="status">
          <Loader2 size={12} aria-hidden className="animate-spin" />
          {task.driver === 'agent' ? t('task.agentWorking') : t('task.working')}
        </p>
      )
    case 'paused':
      return (
        <p className="text-sm" role="status">
          {t('task.paused')}
        </p>
      )
    case 'interrupted':
      return (
        <p className="text-sm" role="status">
          {t('task.interrupted')}
        </p>
      )
    case 'failed': {
      const reason = codeText(task.errorCode, null, 'tasks')
      return (
        <p className="text-sm text-destructive" role="alert">
          {reason ? t('task.failed', { reason }) : t('task.failedGeneric')}
        </p>
      )
    }
    case 'stopped':
      return <p className="text-xs text-muted-foreground">{t('task.stopped')}</p>
    case 'done':
      return <p className="text-xs text-muted-foreground">{t('task.done')}</p>
    default:
      return null
  }
}

function UndoLines({ report }: { report: UndoReport }) {
  const { t } = useTranslation('tasks')
  return (
    <div className="flex flex-col gap-0.5 text-xs" role="status">
      <p>{t('task.undone', { count: report.undone })}</p>
      {report.kept.map((k) => {
        const title = k.title.trim() || t('task.untitled')
        const text =
          k.reason === 'edited'
            ? k.by.length > 0
              ? t('task.keptEdited', { title, by: k.by.join(', ') })
              : t('task.keptEditedNobody', { title })
            : k.reason === 'entries_added'
              ? t('task.keptEntriesAdded', { title })
              : k.reason === 'column_in_use'
                ? t('task.keptColumnInUse', { title })
                : t('task.keptNoAccess', { title })
        return (
          <p key={`${k.id}-${k.reason}`} className="text-muted-foreground">
            {text}
          </p>
        )
      })}
    </div>
  )
}

function StepLine({ step, onOpenLink }: { step: TaskStep; onOpenLink: (l: TaskLink) => void }) {
  const { t } = useTranslation('tasks')
  if (step.kind === 'text') {
    // The model's words, shown as text, never as markup.
    return <li className="whitespace-pre-wrap">{step.text.replace(/\[\[[0-9a-f-]{36}\]\]/gi, '').trim()}</li>
  }
  const Icon =
    step.status === 'done' ? Check : step.status === 'waiting' ? Hourglass : step.status === 'declined' ? CircleSlash : CircleAlert
  const label = KNOWN_TOOLS.has(step.tool) ? t(`tool.${step.tool}` as 'tool.search') : t('tool.other', { tool: step.tool })
  return (
    <li className="flex flex-col gap-0.5">
      <span className="inline-flex items-center gap-1.5 text-xs text-muted-foreground">
        <Icon size={12} aria-hidden />
        {label}
        <span className="sr-only">, {t(`stepStatus.${step.status}`)}</span>
        {step.status !== 'done' && <span aria-hidden>· {t(`stepStatus.${step.status}`)}</span>}
      </span>
      {step.links.length > 0 && (
        <span className="flex flex-wrap gap-1 pl-4">
          {step.links.map((l) => (
            <LinkChip key={`${l.id}-${l.change}`} link={l} onOpen={onOpenLink} />
          ))}
        </span>
      )}
    </li>
  )
}

function LinkChip({ link, onOpen }: { link: TaskLink; onOpen: (l: TaskLink) => void }) {
  const { t } = useTranslation('tasks')
  const Icon = LINK_ICONS[link.kind] ?? FileText
  const title = link.title.trim() || t('task.untitled')
  return (
    <button
      type="button"
      onClick={() => onOpen(link)}
      aria-label={t('link.open', { title })}
      className="inline-flex max-w-full items-center gap-1 rounded border border-border bg-muted/50 px-1.5 text-xs hover:bg-muted focus:outline-none focus-visible:ring-1 focus-visible:ring-ring pointer-coarse:py-1"
    >
      <Icon size={11} aria-hidden className="shrink-0 text-muted-foreground" />
      <span className="truncate">{title}</span>
      <span className="text-[10px] text-muted-foreground">{t(`link.${link.change}`)}</span>
    </button>
  )
}

function shown(value: unknown, empty: string): string {
  if (value === null || value === undefined || value === '') return empty
  if (Array.isArray(value)) return value.join(', ')
  // Dates are stored at midnight UTC: shown as that day wherever one is.
  if (typeof value === 'string' && /^\d{4}-\d{2}-\d{2}T/.test(value)) {
    return formatDate(value, { dateStyle: 'medium', timeZone: 'UTC' })
  }
  if (typeof value === 'object') return JSON.stringify(value)
  return String(value)
}

function PendingPanel({
  pending,
  busy,
  error,
  onApprove,
  onDecline,
  onCreate,
}: {
  pending: TaskPending
  busy: boolean
  error: string | null
  onApprove: () => void
  onDecline: () => void
  onCreate: Parameters<typeof ReviewTable>[0]['onCreate']
}) {
  const { t } = useTranslation('tasks')
  if (pending.kind === 'review') {
    return (
      <ReviewTable
        databaseTitle={pending.databaseTitle}
        columns={pending.columns}
        rows={pending.rows}
        busy={busy}
        error={error}
        onCreate={onCreate}
        onDecline={onDecline}
      />
    )
  }
  return (
    <section className="flex flex-col gap-2 rounded-md border border-amber-500/60 p-3" aria-label={t('validation.title')}>
      <h4 className="font-medium">{t('validation.title')}</h4>
      <p className="text-xs text-muted-foreground">{t('validation.intro')}</p>
      <ul className="flex flex-col gap-1.5">
        {pending.items.map((item) => (
          <ValidationLine key={item.id} item={item} tool={pending.tool} />
        ))}
      </ul>
      {error && (
        <p role="alert" className="text-destructive">
          {error}
        </p>
      )}
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" size="sm" onClick={onDecline} disabled={busy}>
          {t('validation.decline')}
        </Button>
        <Button type="button" size="sm" onClick={onApprove} disabled={busy}>
          {t('validation.approve')}
        </Button>
      </div>
    </section>
  )
}

function ValidationLine({ item, tool }: { item: ValidationItem; tool: string }) {
  const { t } = useTranslation('tasks')
  const empty = t('validation.empty')
  const title = item.title.trim() || t('task.untitled')
  return (
    <li className="text-sm">
      <p className="font-medium">
        {item.databaseTitle ? `${item.databaseTitle} › ${title}` : title}
      </p>
      <ul className="ml-3 text-xs">
        {item.changes.map((c, i) => (
          <li key={`${i}-${c.column}`}>
            {tool === 'update_dashboard' && c.column === 'widget' ? (
              <WidgetChangeLine change={c} />
            ) : tool === 'add_columns'
              ? t('validation.newColumn', { column: c.column })
              : tool === 'add_files'
                ? c.after
                  ? t('validation.newFileUnder', { file: c.column, heading: shown(c.after, empty) })
                  : t('validation.newFile', { file: c.column })
                : t('validation.change', {
                    column: c.column === 'title' ? t('validation.title_column') : c.column,
                    before: shown(c.before, empty),
                    after: shown(c.after, empty),
                  })}
          </li>
        ))}
      </ul>
    </li>
  )
}
