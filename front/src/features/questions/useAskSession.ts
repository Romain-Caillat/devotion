import { useCallback, useEffect, useRef, useState } from 'react'
import { ApiError } from '@/lib/api'
import type { StreamModel } from '@/lib/llm'
import { announceTasksChanged, startTask, type Task } from '@/lib/assistant'
import { askDevotion, type Citation, type QuestionTurn } from '@/lib/questions'

/** `task`: the request became a task (`task` holds it as it started). */
export type ExchangeStatus = 'asking' | 'answered' | 'stopped' | 'failed' | 'notConfigured' | 'task'

/** One question and its answer, as it streams. */
export interface Exchange {
  question: string
  text: string
  citations: Citation[]
  status: ExchangeStatus
  /** Tools the model used so far (shown as "searching…"). */
  steps: number
  /** `round_cap` when the model ran out of steps. */
  stop?: string
  /** Error code of a failed answer. */
  code?: string
  /** Error parameters of a refusal (a length limit). */
  params?: Record<string, unknown>
  /** intelligence/work-in-my-space — the task this request started. */
  task?: Task
  /** Names of the files joined to the request. */
  files?: string[]
  askedAt: Date
}

/**
 * intelligence/answer-questions — one conversation with Devotion: each
 * question streams its answer; a follow-up carries the earlier turns.
 * Stopping aborts the request (the server stops the model with it);
 * unmounting stops too.
 *
 * intelligence/work-in-my-space — a request for an action comes back as
 * a `task` frame: the request is started as a task, which runs on the
 * server from then on. A request with files is a task from the start.
 */
export function useAskSession() {
  const [exchanges, setExchanges] = useState<Exchange[]>([])
  const [model, setModel] = useState<StreamModel | null>(null)
  const abortRef = useRef<AbortController | null>(null)
  const exchangesRef = useRef<Exchange[]>([])
  exchangesRef.current = exchanges

  useEffect(() => () => abortRef.current?.abort(), [])

  const patchLast = useCallback((patch: (e: Exchange) => Exchange) => {
    setExchanges((list) => (list.length === 0 ? list : [...list.slice(0, -1), patch(list[list.length - 1])]))
  }, [])

  /** Start `request` as a task on the last exchange. */
  const begin = useCallback(
    async (request: string, files: File[] = []) => {
      try {
        const task = await startTask(request, files)
        announceTasksChanged()
        patchLast((e) => ({ ...e, status: 'task', task }))
      } catch (err) {
        patchLast((e) =>
          err instanceof ApiError && err.code === 'LLM_NOT_CONFIGURED'
            ? { ...e, status: 'notConfigured' }
            : {
                ...e,
                status: 'failed',
                code: err instanceof ApiError ? err.code : 'LLM_UNREACHABLE',
                params: err instanceof ApiError ? err.params : undefined,
              },
        )
      }
    },
    [patchLast],
  )

  /** A request with photos or files: a task from the start. */
  const act = useCallback(
    async (request: string, files: File[]) => {
      const q = request.trim()
      if (!q || abortRef.current) return
      setExchanges((list) => [
        ...list,
        {
          question: q,
          text: '',
          citations: [],
          status: 'asking',
          steps: 0,
          files: files.map((f) => f.name),
          askedAt: new Date(),
        },
      ])
      await begin(q, files)
    },
    [begin],
  )

  const ask = useCallback(
    async (question: string) => {
      const q = question.trim()
      if (!q || abortRef.current) return
      const history: QuestionTurn[] = exchangesRef.current
        .filter((e) => e.status === 'answered' && e.text.trim())
        .flatMap((e) => [
          { role: 'user' as const, text: e.question },
          { role: 'assistant' as const, text: e.text },
        ])
      const controller = new AbortController()
      abortRef.current = controller
      let taskRequest: string | null = null
      setExchanges((list) => [
        ...list,
        { question: q, text: '', citations: [], status: 'asking', steps: 0, askedAt: new Date() },
      ])
      try {
        for await (const ev of askDevotion(q, history, controller.signal)) {
          switch (ev.type) {
            case 'model':
              setModel(ev.model)
              break
            case 'token':
              patchLast((e) => ({ ...e, text: e.text + ev.text }))
              break
            case 'step':
              patchLast((e) => ({ ...e, steps: e.steps + 1 }))
              break
            case 'citation':
              patchLast((e) => ({ ...e, citations: [...e.citations, ev.citation] }))
              break
            case 'task':
              taskRequest = ev.request
              break
            case 'done':
              patchLast((e) => ({ ...e, status: 'answered', stop: ev.stop }))
              break
            case 'error':
              patchLast((e) =>
                ev.code === 'LLM_CANCELLED' ? { ...e, status: 'stopped' } : { ...e, status: 'failed', code: ev.code },
              )
              break
          }
        }
      } catch (err) {
        if (controller.signal.aborted) {
          patchLast((e) => ({ ...e, status: 'stopped' }))
        } else if (err instanceof ApiError && err.code === 'LLM_NOT_CONFIGURED') {
          patchLast((e) => ({ ...e, status: 'notConfigured' }))
        } else {
          patchLast((e) => ({
            ...e,
            status: 'failed',
            code: err instanceof ApiError ? err.code : 'LLM_UNREACHABLE',
            params: err instanceof ApiError ? err.params : undefined,
          }))
        }
      } finally {
        if (abortRef.current === controller) abortRef.current = null
        // A stream that ended without a verdict (aborted between frames).
        patchLast((e) => (e.status === 'asking' ? { ...e, status: 'stopped' } : e))
      }
      if (taskRequest && !controller.signal.aborted) {
        patchLast((e) => ({ ...e, status: 'asking', text: '' }))
        await begin(taskRequest)
      }
    },
    [patchLast, begin],
  )

  const stop = useCallback(() => {
    abortRef.current?.abort()
  }, [])

  const reset = useCallback(() => {
    abortRef.current?.abort()
    setExchanges([])
  }, [])

  const asking = exchanges.some((e) => e.status === 'asking')
  return { exchanges, model, asking, ask, act, stop, reset }
}
