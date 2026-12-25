/**
 * intelligence/answer-questions — a question to Devotion, answered as a
 * stream (`POST /api/questions`, framing of `lib/llm.ts`).
 *
 * Frames beyond the shared ones: `step` `{tool}` while the model looks
 * something up, and one `citation` `{id, title, kind, databaseId?}` per
 * block the answer cites, just before the final `done`. The answer's
 * text marks a citation as `[[id]]`; `answerParts` turns the markers
 * into links.
 */
import { streamModelAnswer, type StreamModel } from './llm'

export type CitationKind = 'entry' | 'page' | 'database' | 'dashboard'

export interface Citation {
  id: string
  title: string
  kind: CitationKind
  databaseId?: string
}

export interface QuestionTurn {
  role: 'user' | 'assistant'
  text: string
}

export type QuestionEvent =
  | { type: 'model'; model: StreamModel }
  | { type: 'token'; text: string }
  | { type: 'step'; tool: string }
  | { type: 'citation'; citation: Citation }
  /** intelligence/cache-model-calls — every block read for this answer,
   *  cited or not, with their databases (ids only). */
  | { type: 'sources'; blockIds: string[] }
  /** intelligence/work-in-my-space — the person asked for an action:
   *  start a task with this request (then `done`, stop `task`). */
  | { type: 'task'; request: string }
  | { type: 'done'; stop: string }
  | { type: 'error'; code: string }

/** Earlier turns sent with a follow-up, each cut to a length (the
 *  server keeps the same, so a long answer never blocks a follow-up). */
export const MAX_HISTORY_TURNS = 10
export const MAX_TURN_CHARS = 4000
export const MAX_QUESTION_CHARS = 2000

function asCitation(data: unknown): Citation | null {
  if (typeof data !== 'object' || data === null) return null
  const d = data as Record<string, unknown>
  if (typeof d.id !== 'string') return null
  const kind = d.kind === 'entry' || d.kind === 'page' || d.kind === 'database' ? d.kind : null
  if (!kind) return null
  return {
    id: d.id,
    title: typeof d.title === 'string' ? d.title : '',
    kind,
    databaseId: typeof d.databaseId === 'string' ? d.databaseId : undefined,
  }
}

/**
 * Ask `question` (with the conversation so far). A refusal before the
 * stream (`LLM_NOT_CONFIGURED`, too long) throws an `ApiError`; aborting
 * `signal` stops the answer and the server's loop with it.
 */
export async function* askDevotion(
  question: string,
  history: QuestionTurn[] = [],
  signal?: AbortSignal,
): AsyncGenerator<QuestionEvent> {
  const turns = history
    .slice(-MAX_HISTORY_TURNS)
    .map((turn) => ({ role: turn.role, text: Array.from(turn.text).slice(0, MAX_TURN_CHARS).join('') }))
  const body = { question, history: turns }
  for await (const ev of streamModelAnswer('/questions', body, signal)) {
    switch (ev.type) {
      case 'model':
      case 'token':
      case 'done':
      case 'error':
        yield ev
        break
      case 'other':
        if (ev.event === 'step') {
          const d = (ev.data ?? {}) as Record<string, unknown>
          yield { type: 'step', tool: typeof d.tool === 'string' ? d.tool : '' }
        } else if (ev.event === 'task') {
          const d = (ev.data ?? {}) as Record<string, unknown>
          if (typeof d.request === 'string' && d.request.trim()) yield { type: 'task', request: d.request }
        } else if (ev.event === 'citation') {
          const citation = asCitation(ev.data)
          if (citation) yield { type: 'citation', citation }
        } else if (ev.event === 'sources') {
          const ids = ((ev.data ?? {}) as Record<string, unknown>).blockIds
          if (Array.isArray(ids)) yield { type: 'sources', blockIds: ids.filter((b): b is string => typeof b === 'string') }
        }
        break
      default:
        break
    }
  }
}

export type AnswerPart = { type: 'text'; text: string } | { type: 'cite'; citation: Citation }

const MARKER = /\[\[\s*([0-9a-fA-F-]{36})\s*\]\]/g

/**
 * The answer split into text and citation links. A marker whose id is
 * not among `citations` is dropped: only blocks the tools returned for
 * this person are cited, anything else was made up by the model. While
 * the answer streams (no citation yet), `pending` hides markers and a
 * half-written one at the end.
 */
export function answerParts(text: string, citations: Citation[], pending = false): AnswerPart[] {
  const byId = new Map(citations.map((c) => [c.id.toLowerCase(), c]))
  const source = pending ? text.replace(/\[\[[^\]]*$/, '') : text
  const parts: AnswerPart[] = []
  let last = 0
  for (const m of source.matchAll(MARKER)) {
    const index = m.index ?? 0
    if (index > last) parts.push({ type: 'text', text: source.slice(last, index) })
    const c = byId.get(m[1].toLowerCase())
    if (c) parts.push({ type: 'cite', citation: c })
    last = index + m[0].length
  }
  if (last < source.length) parts.push({ type: 'text', text: source.slice(last) })
  return parts
}

/** Where a cited block opens. */
export function citationPath(c: Citation): string {
  return c.kind === 'database' || c.kind === 'dashboard' ? `/${c.kind}/${c.id}` : `/page/${c.id}`
}
