import type { TElement } from 'platejs'

/**
 * editor/run-action-buttons — the steps an action button runs, as the
 * server reads them (`devotion_shared::models::action`). Stored in the
 * button's editor node as `actions`; the server runs them with the
 * clicker's rights (`POST /api/blocks/{hostId}/actions/run`).
 *
 * A step of a type this version does not know (written by a newer one)
 * is kept as is and shown as such: editing the button never drops it.
 */

export const ACTION_PROGRAM_VERSION = 1

export type Target =
  | { kind: 'here' }
  | { kind: 'previous' }
  | { kind: 'page'; pageId: string }
  | { kind: 'url'; url: string }

export type TargetKind = Target['kind']

export type CellValues = Record<string, unknown>

export type KnownStep =
  | { type: 'insertTemplate'; id: string; target: Target; templateId: string }
  | { type: 'insertContent'; id: string; target: Target; content: TElement[] }
  | { type: 'createEntry'; id: string; databaseId: string; title?: string; values: CellValues }
  | { type: 'duplicatePage'; id: string; templateId: string; parentId?: string; title?: string }
  | { type: 'setProperty'; id: string; target: Target; property: string; value: unknown }
  | { type: 'open'; id: string; target: Target }

export type StepType = KnownStep['type']

/** A step this version cannot edit or run, kept untouched. */
export interface UnknownStep {
  type: string
  id: string
  [key: string]: unknown
}

export type ActionStep = KnownStep | UnknownStep

export interface ActionProgram {
  version: number
  steps: ActionStep[]
}

/** In menu order: inserting a template page first, the default for new
 *  content; `insertContent` (a copy of the block below the button, taken
 *  when the step is saved) stays for the buttons that already use it. */
export const STEP_TYPES: StepType[] = ['insertTemplate', 'insertContent', 'createEntry', 'duplicatePage', 'setProperty', 'open']

/** Which targets each step offers, in menu order. */
export const TARGETS_OF: Partial<Record<StepType, TargetKind[]>> = {
  insertTemplate: ['here', 'previous', 'page'],
  insertContent: ['here', 'previous', 'page'],
  setProperty: ['here', 'previous'],
  open: ['previous', 'page', 'url'],
}

export function isKnownStep(step: ActionStep): step is KnownStep {
  return (STEP_TYPES as string[]).includes(step.type)
}

/** The editor node of a button (the node type stays `template_button`:
 *  page bodies already hold it). */
export interface ActionButtonNode extends TElement {
  type: 'template_button'
  label?: string
  actions?: ActionProgram
  /** Before action buttons: the nodes inserted below the button. */
  template?: TElement[]
}

function newId(): string {
  return typeof crypto !== 'undefined' && 'randomUUID' in crypto
    ? crypto.randomUUID()
    : `s${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`
}

const EMPTY_PARAGRAPH: TElement = { type: 'p', children: [{ text: '' }] }

/**
 * The button's steps. A template button from before (a `template` and
 * no `actions`) is one step inserting that template below the button,
 * exactly what clicking it did. A button with neither has no steps yet.
 */
export function readProgram(node: ActionButtonNode): ActionProgram {
  const actions = node.actions
  if (actions && Array.isArray(actions.steps)) return actions
  if (!Array.isArray(node.template)) return { version: ACTION_PROGRAM_VERSION, steps: [] }
  const template = node.template.length > 0 ? node.template : [EMPTY_PARAGRAPH]
  return {
    version: ACTION_PROGRAM_VERSION,
    steps: [{ type: 'insertContent', id: 'legacy-template', target: { kind: 'here' }, content: template }],
  }
}

export function newStep(type: StepType): KnownStep {
  const id = newId()
  switch (type) {
    case 'insertTemplate':
      return { type, id, target: { kind: 'here' }, templateId: '' }
    case 'insertContent':
      return { type, id, target: { kind: 'here' }, content: [EMPTY_PARAGRAPH] }
    case 'createEntry':
      return { type, id, databaseId: '', values: {} }
    case 'duplicatePage':
      return { type, id, templateId: '' }
    case 'setProperty':
      return { type, id, target: { kind: 'here' }, property: '', value: '' }
    case 'open':
      return { type, id, target: { kind: 'previous' } }
  }
}

export function moveStep<T>(steps: T[], from: number, to: number): T[] {
  if (to < 0 || to >= steps.length || from === to) return steps
  const next = [...steps]
  const [moved] = next.splice(from, 1)
  next.splice(to, 0, moved)
  return next
}

/** The same check as the server's: only web addresses open. */
export function isOpenableUrl(raw: string): boolean {
  const lower = raw.trim().toLowerCase()
  const rest = lower.startsWith('https://') ? lower.slice(8) : lower.startsWith('http://') ? lower.slice(7) : null
  return rest !== null && rest.length > 0 && !rest.startsWith('/') && ![...raw].some((c) => c.charCodeAt(0) < 0x20)
}

/** Why a step cannot be saved yet, or null. Mirrors the server's rules
 *  that a person can break from the editor. */
export type StepProblem = 'missingDatabase' | 'missingTemplate' | 'missingPage' | 'missingProperty' | 'badUrl' | 'noPrevious'

export function stepProblem(step: ActionStep, index: number): StepProblem | null {
  if (!isKnownStep(step)) return null
  const target = 'target' in step ? step.target : null
  if (index === 0 && target?.kind === 'previous') return 'noPrevious'
  if (target?.kind === 'page' && !target.pageId) return 'missingPage'
  if (target?.kind === 'url' && !isOpenableUrl(target.url)) return 'badUrl'
  switch (step.type) {
    case 'createEntry':
      return step.databaseId ? null : 'missingDatabase'
    case 'insertTemplate':
    case 'duplicatePage':
      return step.templateId ? null : 'missingTemplate'
    case 'setProperty':
      return step.property.trim() ? null : 'missingProperty'
    default:
      return null
  }
}

/**
 * A value typed in a step's value field, in the shape its column takes:
 * a day typed as `2026-10-01` is stored at UTC midnight (like the date
 * picker), a number as a number, tags as a list. Variables stay text:
 * the server fills them in at run time.
 */
export function cellValue(type: string | undefined, raw: string | boolean): unknown {
  if (typeof raw === 'boolean') return raw
  const text = raw.trim()
  switch (type) {
    case 'number': {
      const n = Number(text.replace(',', '.'))
      return text !== '' && Number.isFinite(n) ? n : text
    }
    case 'date':
      return /^\d{4}-\d{2}-\d{2}$/.test(text) ? `${text}T00:00:00Z` : text
    case 'multi-select':
      return text.split(',').map((s) => s.trim()).filter(Boolean)
    default:
      return text
  }
}

/** A stored value back into the text field. */
export function cellText(value: unknown): string {
  if (Array.isArray(value)) return value.join(', ')
  if (typeof value === 'string') return value.replace(/^(\d{4}-\d{2}-\d{2})T00:00:00Z$/, '$1')
  if (value === undefined || value === null) return ''
  return String(value)
}
