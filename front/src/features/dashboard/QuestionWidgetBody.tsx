import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useNavigate } from 'react-router'
import { useTranslation } from 'react-i18next'
import { Loader2, RefreshCw } from 'lucide-react'
import { AnswerText } from '@/features/questions/AnswerText'
import { ApiError } from '@/lib/api'
import { codeText } from '@/lib/errorMessages'
import { formatDateTime } from '@/lib/format'
import { askDevotion, citationPath, type Citation } from '@/lib/questions'
import { parseQuestionConfig, type WidgetLayoutEntry } from '@/lib/types'
import { answeredToday, keepAnswer, readKeptAnswer } from './keptAnswers'

interface Answer {
  text: string
  citations: Citation[]
  status: 'asking' | 'answered' | 'failed' | 'notConfigured'
  code?: string
  at: Date
}

/**
 * The last answer of each pinned question in this tab. A finished one
 * is also kept in the reader's own vault (`keptAnswers.ts`), never in
 * the layout: a dashboard is shared, an answer is its reader's.
 */
const answers = new Map<string, Answer>()

/** Test hook: forget every kept answer. */
export function clearQuestionAnswers() {
  answers.clear()
}

/**
 * intelligence/answer-questions — a pinned question. Asked with the
 * reader's own rights on the first display of the day, then shown with
 * its date and a refresh button (intelligence/cache-model-calls: an
 * answer from earlier today, in this tab or in the vault, is not paid
 * for again). A wall or a restricted device (no personal model, no
 * access to questions) shows a neutral line instead.
 */
export function QuestionWidgetBody({ entry, unavailable = false }: { entry: WidgetLayoutEntry; unavailable?: boolean }) {
  const { t } = useTranslation('questions')
  const navigate = useNavigate()
  const { question } = useMemo(() => parseQuestionConfig(entry.config), [entry.config])
  const key = `${entry.id}:${question}`
  const [answer, setAnswer] = useState<Answer | null>(() => answers.get(key) ?? null)
  const abortRef = useRef<AbortController | null>(null)

  const run = useCallback(async () => {
    if (!question.trim()) return
    abortRef.current?.abort()
    const controller = new AbortController()
    abortRef.current = controller
    let current: Answer = { text: '', citations: [], status: 'asking', at: new Date() }
    const update = (next: Answer) => {
      if (controller.signal.aborted) return
      current = next
      answers.set(key, next)
      setAnswer(next)
    }
    update(current)
    let sources: string[] = []
    try {
      for await (const ev of askDevotion(question, [], controller.signal)) {
        if (ev.type === 'token') update({ ...current, text: current.text + ev.text })
        else if (ev.type === 'citation') update({ ...current, citations: [...current.citations, ev.citation] })
        else if (ev.type === 'sources') sources = ev.blockIds
        else if (ev.type === 'done') {
          update({ ...current, status: 'answered', at: new Date() })
          if (!controller.signal.aborted) {
            const { text, citations, at } = current
            void keepAnswer(entry.id, question, { text, citations, at: at.getTime() }, sources)
          }
        }
        else if (ev.type === 'error') update({ ...current, status: 'failed', code: ev.code })
      }
    } catch (err) {
      if (controller.signal.aborted) return
      if (err instanceof ApiError && err.code === 'LLM_NOT_CONFIGURED') update({ ...current, status: 'notConfigured' })
      else update({ ...current, status: 'failed', code: err instanceof ApiError ? err.code : undefined })
    } finally {
      if (abortRef.current === controller) abortRef.current = null
    }
  }, [entry.id, key, question])

  useEffect(() => {
    if (unavailable) return
    const inTab = answers.get(key)
    if (inTab && (inTab.status !== 'answered' || answeredToday(inTab.at.getTime()))) return
    let cancelled = false
    void (async () => {
      const kept = inTab ? null : await readKeptAnswer(entry.id, question)
      if (cancelled) return
      if (kept && answeredToday(kept.at)) {
        const next: Answer = { text: kept.text, citations: kept.citations, status: 'answered', at: new Date(kept.at) }
        answers.set(key, next)
        setAnswer(next)
        return
      }
      void run()
    })()
    return () => {
      cancelled = true
    }
  }, [entry.id, key, question, run, unavailable])
  // Leaving the dashboard stops a running answer; the next visit asks again.
  useEffect(
    () => () => {
      if (!abortRef.current) return
      abortRef.current.abort()
      abortRef.current = null
      if (answers.get(key)?.status === 'asking') answers.delete(key)
    },
    [key],
  )

  const open = (c: Citation) => navigate(citationPath(c))

  return (
    <div className="flex h-full flex-col gap-2 text-sm">
      <p className="font-medium">{question}</p>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {unavailable ? (
          <p className="text-muted-foreground">{t('widget.unavailable')}</p>
        ) : !answer || answer.status === 'asking' ? (
          <>
            {answer?.text && <AnswerText text={answer.text} citations={[]} pending onOpen={open} />}
            <p className="inline-flex items-center gap-1.5 text-xs text-muted-foreground">
              <Loader2 size={12} aria-hidden className="animate-spin" />
              {t('widget.asking')}
            </p>
          </>
        ) : answer.status === 'notConfigured' ? (
          <p className="text-muted-foreground">
            {t('widget.notConfigured')}{' '}
            <button
              type="button"
              onClick={() => navigate('/settings#assistant')}
              className="underline underline-offset-2 hover:text-foreground"
            >
              {t('widget.openSettings')}
            </button>
          </p>
        ) : answer.status === 'failed' ? (
          <p className="text-destructive" role="alert">
            {(() => {
              const reason = codeText(answer.code)
              return reason ? t('widget.failed', { reason }) : t('widget.failedGeneric')
            })()}
          </p>
        ) : answer.text.trim() ? (
          <AnswerText text={answer.text} citations={answer.citations} onOpen={open} />
        ) : (
          <p className="text-muted-foreground">{t('widget.empty')}</p>
        )}
      </div>
      {!unavailable && answer && answer.status !== 'asking' && (
        <div className="flex items-center justify-between gap-2 text-[11px] text-muted-foreground">
          <span>{t('widget.answeredAt', { date: formatDateTime(answer.at) })}</span>
          <button
            type="button"
            onClick={() => void run()}
            className="inline-flex items-center gap-1 rounded px-1 hover:bg-muted hover:text-foreground focus:outline-none focus-visible:ring-1 focus-visible:ring-ring pointer-coarse:min-h-11"
          >
            <RefreshCw size={11} aria-hidden />
            {t('widget.refresh')}
          </button>
        </div>
      )}
    </div>
  )
}
