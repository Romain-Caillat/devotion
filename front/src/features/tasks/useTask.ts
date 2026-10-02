import { useCallback, useEffect, useRef, useState } from 'react'
import {
  TASK_POLL_MS,
  announceTasksChanged,
  decideTask,
  getTask,
  retryTask,
  stopTask,
  undoTask,
  type ReviewedRow,
  type Task,
} from '@/lib/assistant'

/**
 * intelligence/work-in-my-space — one task, followed while it runs. The
 * task runs on the server: this only asks for it again every
 * `TASK_POLL_MS` while it is `running`, and stops asking once it waits,
 * ends or the screen goes. Every answer of the person returns the task
 * as it is then.
 */
export function useTask(id: string, initial?: Task | null) {
  const [task, setTask] = useState<Task | null>(initial ?? null)
  const [loadError, setLoadError] = useState(false)
  const [busy, setBusy] = useState(false)
  const alive = useRef(true)

  useEffect(() => {
    alive.current = true
    return () => {
      alive.current = false
    }
  }, [])

  const load = useCallback(async () => {
    try {
      const t = await getTask(id)
      if (!alive.current) return
      setTask(t)
      setLoadError(false)
    } catch {
      if (alive.current) setLoadError(true)
    }
  }, [id])

  useEffect(() => {
    if (!initial) void load()
    // `initial` only seeds the first render.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [load])

  const running = task?.status === 'running'
  useEffect(() => {
    if (!running) return
    const timer = window.setInterval(() => void load(), TASK_POLL_MS)
    return () => window.clearInterval(timer)
  }, [running, load])

  /** Run an action; the task it returns replaces the shown one. */
  const act = useCallback(async (action: () => Promise<Task>) => {
    setBusy(true)
    try {
      const t = await action()
      if (alive.current) setTask(t)
      announceTasksChanged()
    } finally {
      if (alive.current) setBusy(false)
    }
  }, [])

  return {
    task,
    loadError,
    busy,
    reload: load,
    approve: (callId: string) => act(() => decideTask(id, callId, 'approve')),
    decline: (callId: string) => act(() => decideTask(id, callId, 'decline')),
    create: (callId: string, rows: ReviewedRow[]) => act(() => decideTask(id, callId, 'create', rows)),
    retry: () => act(() => retryTask(id)),
    stop: () => act(() => stopTask(id)),
    undo: () => act(() => undoTask(id)),
  }
}
