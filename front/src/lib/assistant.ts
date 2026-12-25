import { apiRequest } from './api'

/**
 * intelligence/work-in-my-space — the assistant's tasks. A request that
 * creates or changes something in the person's space runs on the server
 * as a task; the screen follows it by asking for it again
 * (`TASK_POLL_MS`) while it runs.
 *
 * `status`: running · waiting (`pending` says for what) · paused (the
 * household's spending cap) · interrupted (a server restart) · stopped ·
 * failed (`errorCode`) · done · undone.
 */

export type TaskStatus =
  | 'running'
  | 'waiting'
  | 'paused'
  | 'interrupted'
  | 'stopped'
  | 'failed'
  | 'done'
  | 'undone'

export const TASK_POLL_MS = 1000
/** How often the sidebar badge asks for waiting tasks. */
export const WAITING_POLL_MS = 30_000
export const MAX_TASK_FILES = 5
export const MAX_REQUEST_CHARS = 4000

export type LinkKind = 'entry' | 'page' | 'database' | 'dashboard'

/** A block a step read, created or changed. */
export interface TaskLink {
  id: string
  title: string
  kind: LinkKind
  databaseId?: string
  change: 'read' | 'created' | 'modified'
}

export type TaskStep =
  | { kind: 'text'; text: string }
  | {
      kind: 'tool'
      callId: string
      tool: string
      status: 'done' | 'waiting' | 'declined' | 'failed'
      links: TaskLink[]
    }

export type ColumnType = 'text' | 'number' | 'date' | 'boolean' | 'select' | 'multi-select'

export interface ReviewColumn {
  name: string
  type: ColumnType
  options: string[]
}

export type ReviewFlag = 'doubtful' | 'ambiguous_date' | 'invalid_number' | 'new_option'

export interface ReviewRow {
  title: string
  values: Record<string, unknown>
  /** Column → why the cell is highlighted. */
  flags: Record<string, ReviewFlag>
  /** Column → what was read, for a flagged cell. */
  written: Record<string, string>
}

export interface ValidationChange {
  column: string
  before: unknown
  after: unknown
}

export interface ValidationItem {
  id: string
  title: string
  kind: LinkKind
  databaseId?: string
  databaseTitle?: string
  changes: ValidationChange[]
}

export type TaskPending =
  | { kind: 'validation'; callId: string; tool: string; items: ValidationItem[] }
  | {
      kind: 'review'
      callId: string
      databaseId: string
      databaseTitle: string
      columns: ReviewColumn[]
      rows: ReviewRow[]
    }

export interface UndoReport {
  undone: number
  kept: {
    id: string
    title: string
    kind: LinkKind
    databaseId?: string | null
    /** `edited`, `entries_added`, `column_in_use`, `no_access`. */
    reason: string
    by: string[]
  }[]
}

export interface Task {
  id: string
  request: string
  status: TaskStatus
  model: { label: string; egress: string } | null
  /** `agent`: an external agent drives it over MCP; `model`: Devotion's assistant. */
  driver: 'model' | 'agent'
  plan: string[]
  steps: TaskStep[]
  pending: TaskPending | null
  errorCode: string | null
  undoReport: UndoReport | null
  attachments: { name: string; kind: 'image' | 'pdf' | 'text' }[]
  canUndo: boolean
  createdAt: string
  updatedAt: string
}

export interface TaskSummary {
  id: string
  request: string
  status: TaskStatus
  createdAt: string
  updatedAt: string
}

/** A row as the person sends it back from the review table. */
export interface ReviewedRow {
  title: string
  values: Record<string, unknown>
}

export function isActive(status: TaskStatus): boolean {
  return status === 'running'
}

/** Start a task. Refused at once (an `ApiError`) without a model, with
 *  an unreadable file, or with photos for a model that reads no image. */
export function startTask(request: string, files: File[] = []): Promise<Task> {
  const form = new FormData()
  form.append('request', request)
  for (const f of files) form.append('file', f, f.name)
  return apiRequest<Task>('/assistant/tasks', { method: 'POST', body: form })
}

export function getTask(id: string): Promise<Task> {
  return apiRequest<Task>(`/assistant/tasks/${id}`)
}

export function listTasks(): Promise<TaskSummary[]> {
  return apiRequest<TaskSummary[]>('/assistant/tasks')
}

export async function waitingTaskCount(): Promise<number> {
  const { count } = await apiRequest<{ count: number }>('/assistant/tasks/waiting')
  return count
}

export function decideTask(
  id: string,
  callId: string,
  answer: 'approve' | 'decline' | 'create',
  rows?: ReviewedRow[],
): Promise<Task> {
  return apiRequest<Task>(`/assistant/tasks/${id}/decide`, {
    method: 'POST',
    body: rows ? { callId, answer, rows } : { callId, answer },
  })
}

export function retryTask(id: string): Promise<Task> {
  return apiRequest<Task>(`/assistant/tasks/${id}/retry`, { method: 'POST' })
}

export function stopTask(id: string): Promise<Task> {
  return apiRequest<Task>(`/assistant/tasks/${id}/stop`, { method: 'POST' })
}

export function undoTask(id: string): Promise<Task> {
  return apiRequest<Task>(`/assistant/tasks/${id}/undo`, { method: 'POST' })
}

/** intelligence/show-agent-activity — undo one change of a task. */
export function undoTaskChange(
  id: string,
  opKey: string,
): Promise<{ undone: boolean; kept: unknown | null }> {
  return apiRequest(`/assistant/tasks/${id}/undo-change`, { method: 'POST', body: { opKey } })
}

export function eraseTask(id: string): Promise<void> {
  return apiRequest<void>(`/assistant/tasks/${id}`, { method: 'DELETE' })
}

export function eraseAllTasks(): Promise<{ erased: number }> {
  return apiRequest<{ erased: number }>('/assistant/tasks', { method: 'DELETE' })
}

/** Tells every screen showing tasks (the badge, the list) to look again. */
export const TASKS_CHANGED_EVENT = 'devotion:tasks-changed'

export function announceTasksChanged(): void {
  window.dispatchEvent(new Event(TASKS_CHANGED_EVENT))
}
