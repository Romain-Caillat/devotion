import { useCallback, useEffect, useState } from 'react'
import { useNavigate } from 'react-router'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { AlertTriangle, Check, CircleAlert, Eye } from 'lucide-react'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Skeleton } from '@/components/ui/skeleton'
import {
  getAgentActivity,
  type ActivityBlock,
  type ActivityChange,
  type ActivityTask,
  type AgentActivity,
} from '@/lib/api'
import { decideTask, TASKS_CHANGED_EVENT, undoTask, undoTaskChange } from '@/lib/assistant'
import { errorText } from '@/features/settings/errorText'
import { ValidationLine } from '@/features/tasks/TaskView'
import { formatRelativeTime } from '@/lib/format'

/** Where a block of the panel opens, when it can. */
function blockPath(block: ActivityBlock): string | null {
  if (!block.alive) return null
  switch (block.blockType) {
    case 'collection':
      return `/database/${block.id}`
    case 'page':
    case 'entry':
      return `/page/${block.id}`
    default:
      return null
  }
}

/** A change the panel can take back on its own. An agent's task stays
 * `running` between its calls: a line is undoable then too (the server
 * waits for the call in progress to end). */
function undoable(task: ActivityTask, change: ActivityChange): boolean {
  return (
    change.undoneAt === null &&
    change.kind !== 'set_cover' &&
    change.block.alive &&
    task.status !== 'undone'
  )
}

function Values({ values }: { values: Record<string, unknown> | null }) {
  const shown = (values?.values ?? values) as Record<string, unknown> | null
  if (!shown || typeof shown !== 'object') return <span>—</span>
  return (
    <dl className="grid grid-cols-[auto_1fr] gap-x-2">
      {Object.entries(shown).map(([k, v]) => (
        <div key={k} className="contents">
          <dt className="text-muted-foreground">{k}</dt>
          <dd className="break-words">{typeof v === 'string' ? v : JSON.stringify(v)}</dd>
        </div>
      ))}
    </dl>
  )
}

function ChangeLine({
  task,
  change,
  onDone,
}: {
  task: ActivityTask
  change: ActivityChange
  onDone: () => void
}) {
  const { t } = useTranslation('agents')
  const navigate = useNavigate()
  const [diff, setDiff] = useState(false)
  const [busy, setBusy] = useState(false)
  const title = change.block.title || t('activity.untitled')
  const what = `${t(`activity.kinds.${change.kind}`)} « ${title} »`
  const path = blockPath(change.block)
  const undone = change.undoneAt !== null || task.status === 'undone'

  async function undo() {
    setBusy(true)
    try {
      const out = await undoTaskChange(task.id, change.opKey)
      toast.success(out.undone ? t('activity.undoneLine') : t('activity.keptLine'))
      window.dispatchEvent(new Event(TASKS_CHANGED_EVENT))
      onDone()
    } catch (err) {
      toast.error(errorText(err, 'tasks', t('activity.undoLineFailed')))
    } finally {
      setBusy(false)
    }
  }

  return (
    <li className="flex flex-col gap-1 text-sm">
      <div className="flex flex-wrap items-center gap-2">
        <span className={`min-w-0 flex-1 ${undone ? 'text-muted-foreground line-through' : ''}`}>
          {t(`activity.kinds.${change.kind}`)}{' '}
          <span className="font-medium">« {title} »</span>
          {!change.block.alive && !undone && (
            <span className="text-muted-foreground"> {t('activity.gone')}</span>
          )}
        </span>
        {undone && <span className="text-xs text-muted-foreground">{t('activity.undoneMark')}</span>}
        {change.kind === 'modified_entry' && (
          <Button variant="ghost" size="sm" onClick={() => setDiff((d) => !d)}>
            {diff ? t('activity.hideDiff') : t('activity.diff')}
          </Button>
        )}
        {path && (
          <Button variant="ghost" size="sm" onClick={() => void navigate(path)}>
            {t('activity.open_')}
          </Button>
        )}
        {undoable(task, change) && (
          <Button
            variant="ghost"
            size="sm"
            disabled={busy}
            aria-label={t('activity.undoLineLabel', { what })}
            onClick={() => void undo()}
          >
            {t('activity.undoLine')}
          </Button>
        )}
      </div>
      {diff && (
        <div className="grid grid-cols-2 gap-3 rounded-md bg-muted p-2 text-xs">
          <div>
            <p className="mb-1 font-medium">{t('activity.before')}</p>
            <Values values={change.before} />
          </div>
          <div>
            <p className="mb-1 font-medium">{t('activity.after')}</p>
            <Values values={change.after} />
          </div>
        </div>
      )}
    </li>
  )
}

function TaskBlock({ task, onChanged }: { task: ActivityTask; onChanged: () => void }) {
  const { t } = useTranslation('agents')
  const navigate = useNavigate()
  const [busy, setBusy] = useState(false)
  const live = task.changes.some((c) => c.undoneAt === null)
  const pending = task.pending

  async function act(run: () => Promise<unknown>, ok: string, failed: string) {
    setBusy(true)
    try {
      await run()
      toast.success(ok)
      window.dispatchEvent(new Event(TASKS_CHANGED_EVENT))
      onChanged()
    } catch (err) {
      toast.error(errorText(err, 'tasks', failed))
    } finally {
      setBusy(false)
    }
  }

  return (
    <section className="flex flex-col gap-2 rounded-md border border-border p-3" aria-label={task.request}>
      <header className="flex flex-wrap items-baseline justify-between gap-2">
        <h4 className="min-w-0 flex-1 text-sm font-semibold">{task.request}</h4>
        <span className="text-xs text-muted-foreground">
          {t(`activity.status.${task.status}`, { defaultValue: task.status })} ·{' '}
          {formatRelativeTime(task.updatedAt)}
        </span>
      </header>
      {task.pending && (
        <div className="flex flex-col gap-2 rounded-md border border-amber-500/40 bg-amber-500/10 p-2 text-sm">
          {pending?.kind === 'validation' && pending.items.length > 0 && (
            // What "Approve" would write, shown before the buttons.
            <ul className="flex flex-col gap-1.5" data-testid="agent-pending-change">
              {pending.items.map((item) => (
                <ValidationLine key={item.id} item={item} tool={pending.tool} />
              ))}
            </ul>
          )}
          <div className="flex flex-wrap items-center gap-2">
            <CircleAlert size={14} aria-hidden className="shrink-0" />
            <span className="flex-1">{t(`activity.status.waiting`)}</span>
            {task.pending.kind === 'validation' ? (
              <>
                <Button
                  size="sm"
                  disabled={busy}
                  onClick={() =>
                    void act(
                      () => decideTask(task.id, task.pending!.callId, 'approve'),
                      t('activity.decided'),
                      t('activity.decideFailed'),
                    )
                  }
                >
                  {t('activity.approve')}
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  disabled={busy}
                  onClick={() =>
                    void act(
                      () => decideTask(task.id, task.pending!.callId, 'decline'),
                      t('activity.decided'),
                      t('activity.decideFailed'),
                    )
                  }
                >
                  {t('activity.decline')}
                </Button>
              </>
            ) : (
              <Button size="sm" onClick={() => void navigate(`/tasks/${task.id}`)}>
                {t('activity.review')}
              </Button>
            )}
          </div>
        </div>
      )}
      {task.changes.length > 0 && (
        <ul className="flex flex-col gap-1">
          {task.changes.map((c) => (
            <ChangeLine key={c.opKey} task={task} change={c} onDone={onChanged} />
          ))}
        </ul>
      )}
      {live && task.status !== 'undone' && (
        <div className="flex justify-end">
          <Button
            variant="ghost"
            size="sm"
            disabled={busy}
            onClick={() =>
              void act(() => undoTask(task.id), t('activity.undoTaskDone'), t('activity.undoTaskFailed'))
            }
          >
            {t('activity.undoTask')}
          </Button>
        </div>
      )}
    </section>
  )
}

/**
 * intelligence/show-agent-activity — what one agent read, did and waits
 * for, at a glance: counters first, then alerts, then each task with
 * one line per change (open it, see the change, undo it alone), and the
 * reads folded away.
 */
export function AgentActivityDialog({
  tokenId,
  open,
  onOpenChange,
  onRevoke,
}: {
  tokenId: string
  open: boolean
  onOpenChange: (open: boolean) => void
  onRevoke?: () => void
}) {
  const { t } = useTranslation('agents')
  const navigate = useNavigate()
  const [activity, setActivity] = useState<AgentActivity | null>(null)
  const [failed, setFailed] = useState(false)

  const load = useCallback(() => {
    getAgentActivity(tokenId)
      .then((a) => {
        setActivity(a)
        setFailed(false)
      })
      .catch(() => setFailed(true))
  }, [tokenId])

  useEffect(() => {
    if (open) load()
  }, [open, load])

  const agent = activity?.agent
  const used = agent?.revoked
    ? t('activity.revoked')
    : agent?.lastUsedAt
      ? t('activity.lastUsed', { when: formatRelativeTime(agent.lastUsedAt) })
      : t('activity.neverUsed')

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-h-[85vh] overflow-y-auto sm:max-w-2xl" data-testid="agent-activity">
        <DialogHeader>
          <DialogTitle>{t('activity.title', { name: agent?.name ?? '…' })}</DialogTitle>
          <DialogDescription>{agent ? used : ' '}</DialogDescription>
        </DialogHeader>

        {failed && <p className="text-sm text-destructive">{t('activity.loadFailed')}</p>}
        {!activity && !failed && (
          <div className="flex flex-col gap-2">
            <Skeleton className="h-8 w-full" />
            <Skeleton className="h-24 w-full" />
          </div>
        )}

        {activity && (
          <div className="flex flex-col gap-4">
            <dl className="grid grid-cols-3 gap-2 text-center">
              <div className="rounded-md border border-border p-2">
                <dt className="flex items-center justify-center gap-1 text-xs text-muted-foreground">
                  <CircleAlert size={12} aria-hidden /> {t('activity.counts.waiting')}
                </dt>
                <dd className="text-xl font-semibold">{activity.counts.waiting}</dd>
              </div>
              <div className="rounded-md border border-border p-2">
                <dt className="flex items-center justify-center gap-1 text-xs text-muted-foreground">
                  <Check size={12} aria-hidden /> {t('activity.counts.done')}
                </dt>
                <dd className="text-xl font-semibold">{activity.counts.done}</dd>
              </div>
              <div className="rounded-md border border-border p-2">
                <dt className="flex items-center justify-center gap-1 text-xs text-muted-foreground">
                  <Eye size={12} aria-hidden /> {t('activity.counts.reads')}
                </dt>
                <dd className="text-xl font-semibold">{activity.counts.reads}</dd>
              </div>
            </dl>

            {activity.alerts.map((a, i) => (
              <p
                key={i}
                role="alert"
                className="flex items-start gap-2 rounded-md border border-destructive/40 bg-destructive/10 p-2 text-sm"
              >
                <AlertTriangle size={14} aria-hidden className="mt-0.5 shrink-0" />
                {a.kind === 'newAddress'
                  ? t('activity.alerts.newAddress', {
                      address: a.address,
                      when: formatRelativeTime(a.since),
                    })
                  : t('activity.alerts.manyReads', { count: a.count })}
              </p>
            ))}

            {activity.tasks.length === 0 && activity.reads.length === 0 && (
              <p className="text-sm text-muted-foreground">{t('activity.empty')}</p>
            )}
            {activity.tasks.map((task) => (
              <TaskBlock key={task.id} task={task} onChanged={load} />
            ))}

            {activity.reads.length > 0 && (
              <details className="rounded-md border border-border p-3 text-sm">
                <summary className="cursor-pointer font-medium">
                  {t('activity.reads', { count: activity.reads.length })}
                </summary>
                <ul className="mt-2 flex flex-col gap-1">
                  {activity.reads.map((r) => {
                    const path = blockPath(r.block)
                    const title = r.block.title || t('activity.untitled')
                    return (
                      <li key={r.block.id} className="flex items-center justify-between gap-2">
                        {path ? (
                          <button
                            type="button"
                            className="min-w-0 truncate text-left hover:underline"
                            onClick={() => void navigate(path)}
                          >
                            {title}
                          </button>
                        ) : (
                          <span className="min-w-0 truncate text-muted-foreground">{title}</span>
                        )}
                        <span className="shrink-0 text-xs text-muted-foreground">
                          {formatRelativeTime(r.at)}
                        </span>
                      </li>
                    )
                  })}
                </ul>
              </details>
            )}

            {onRevoke && !agent?.revoked && (
              <div className="flex justify-end border-t border-border pt-3">
                <Button variant="ghost" className="text-destructive" onClick={onRevoke}>
                  {t('activity.revoke')}
                </Button>
              </div>
            )}
          </div>
        )}
      </DialogContent>
    </Dialog>
  )
}
