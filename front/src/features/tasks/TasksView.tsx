import { useCallback, useEffect, useState } from 'react'
import { useNavigate, useParams } from 'react-router'
import { useTranslation } from 'react-i18next'
import { useDocumentTitle } from '@/lib/documentTitle'
import { toast } from 'sonner'
import { ArrowLeft } from 'lucide-react'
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
import { ItemMenu, ItemMenuItem } from '@/components/ui/item-menu'
import {
  TASKS_CHANGED_EVENT,
  announceTasksChanged,
  eraseAllTasks,
  eraseTask,
  listTasks,
  type TaskLink,
  type TaskSummary,
} from '@/lib/assistant'
import { apiErrorMessage } from '@/lib/errorMessages'
import { formatDateTime } from '@/lib/format'
import { TaskView } from './TaskView'

/** Where a link of a task opens. */
export function taskLinkPath(link: Pick<TaskLink, 'id' | 'kind'>): string {
  return link.kind === 'database' || link.kind === 'dashboard' ? `/${link.kind}/${link.id}` : `/page/${link.id}`
}

/**
 * intelligence/work-in-my-space — the "Tasks" screen: the person's
 * tasks, newest first, the waiting ones first in line to answer; one
 * opens with its plan and steps. History stays until erased, one task
 * (its menu) or all of them.
 */
export function TasksView() {
  const { t } = useTranslation(['tasks', 'sidebar'])
  // The tab says what the sidebar says (owner's choice).
  useDocumentTitle(t('sidebar:nav.tasks'))
  const { id } = useParams<{ id?: string }>()
  const navigate = useNavigate()
  const [tasks, setTasks] = useState<TaskSummary[] | null>(null)
  const [failed, setFailed] = useState(false)
  const [confirmAll, setConfirmAll] = useState(false)

  const load = useCallback(() => {
    listTasks()
      .then((list) => {
        setTasks(list)
        setFailed(false)
      })
      .catch(() => setFailed(true))
  }, [])

  useEffect(() => {
    load()
    window.addEventListener(TASKS_CHANGED_EVENT, load)
    return () => window.removeEventListener(TASKS_CHANGED_EVENT, load)
  }, [load])

  const erase = async (taskId: string) => {
    try {
      await eraseTask(taskId)
      announceTasksChanged()
      if (taskId === id) navigate('/tasks')
    } catch (e) {
      toast.error(apiErrorMessage(e, 'tasks') ?? t('screen.eraseFailed'))
    }
  }
  const eraseAll = async () => {
    try {
      await eraseAllTasks()
      toast.success(t('screen.erased'))
      announceTasksChanged()
    } catch (e) {
      toast.error(apiErrorMessage(e, 'tasks') ?? t('screen.eraseFailed'))
    }
  }

  if (id) {
    return (
      <div className="flex min-h-0 flex-1 flex-col overflow-y-auto p-4 md:p-6">
        <div className="mx-auto flex w-full max-w-3xl flex-col gap-3">
          <Button variant="ghost" size="sm" className="self-start" onClick={() => navigate('/tasks')}>
            <ArrowLeft size={14} aria-hidden />
            {t('screen.back')}
          </Button>
          <TaskView key={id} taskId={id} onOpenLink={(l) => navigate(taskLinkPath(l))} />
        </div>
      </div>
    )
  }

  const waiting = tasks?.filter((x) => x.status === 'waiting') ?? []
  const others = tasks?.filter((x) => x.status !== 'waiting') ?? []

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-y-auto p-4 md:p-6">
      <div className="mx-auto flex w-full max-w-3xl flex-col gap-3">
        <h1 className="text-xl font-semibold">{t('screen.title')}</h1>
        <p className="text-sm text-muted-foreground">{t('screen.intro')}</p>
        {failed && !tasks && (
          <div className="flex items-center gap-2">
            <p role="alert" className="text-destructive">
              {t('screen.loadFailed')}
            </p>
            <Button size="sm" variant="outline" onClick={load}>
              {t('screen.retry')}
            </Button>
          </div>
        )}
        {tasks && tasks.length === 0 && <p className="text-sm">{t('screen.empty')}</p>}
        {tasks && tasks.length > 0 && (
          <ul className="flex flex-col gap-1" aria-label={t('screen.title')}>
            {[...waiting, ...others].map((task) => (
              <li key={task.id}>
                <ItemMenu
                  render={
                    <button
                      type="button"
                      onClick={() => navigate(`/tasks/${task.id}`)}
                      className="flex w-full flex-col items-start gap-0.5 rounded-md border border-border px-3 py-2 text-left text-sm hover:bg-muted focus:outline-none focus-visible:ring-1 focus-visible:ring-ring"
                    >
                      <span className="line-clamp-2">{task.request}</span>
                      <span
                        className={`text-xs ${task.status === 'waiting' ? 'font-medium text-amber-700 dark:text-amber-400' : 'text-muted-foreground'}`}
                      >
                        {t(`status.${task.status}`)} · {formatDateTime(task.createdAt)}
                      </span>
                    </button>
                  }
                >
                  <ItemMenuItem
                    onClick={() => void erase(task.id)}
                    disabled={task.status === 'running' || task.status === 'waiting'}
                  >
                    {t('screen.erase')}
                  </ItemMenuItem>
                </ItemMenu>
              </li>
            ))}
          </ul>
        )}
        {tasks && tasks.length > 0 && (
          <div>
            <Button variant="outline" size="sm" onClick={() => setConfirmAll(true)}>
              {t('screen.eraseAll')}
            </Button>
          </div>
        )}
      </div>
      <AlertDialog open={confirmAll} onOpenChange={setConfirmAll}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t('screen.eraseAllTitle')}</AlertDialogTitle>
            <AlertDialogDescription>{t('screen.eraseAllDescription')}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t('validation.decline')}</AlertDialogCancel>
            <AlertDialogAction
              onClick={() => {
                setConfirmAll(false)
                void eraseAll()
              }}
            >
              {t('screen.eraseAllConfirm')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
