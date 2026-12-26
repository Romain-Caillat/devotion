/**
 * editor/restore-page-history — what changed between two versions of a
 * page, as the reader sees it: one line per top-level block, compared
 * by its text.
 */

import type { ParseKeys } from 'i18next'
import { i18n } from '@/i18n'
import { isProtected } from '@/lib/crypto/values'
import { isComputedType, type Property } from '@/lib/types'

export type DiffLine = { kind: 'same' | 'added' | 'removed'; text: string }

type AnyNode = { type?: string; text?: string; children?: unknown[]; [key: string]: unknown }

/** Blocks without text still deserve a line, or removing one is invisible. */
const PLACEHOLDERS: Record<string, ParseKeys<'editor'>> = {
  img: 'history.placeholders.image',
  video: 'history.placeholders.video',
  audio: 'history.placeholders.audio',
  file: 'history.placeholders.file',
  media_embed: 'history.placeholders.embed',
  hr: 'history.placeholders.divider',
  database_view: 'history.placeholders.database',
  table: 'history.placeholders.table',
  equation: 'history.placeholders.equation',
  toc: 'history.placeholders.toc',
}

function nodeText(node: AnyNode): string {
  if (typeof node.text === 'string') return node.text
  if (node.type === 'page_link') return `→ ${typeof node.title === 'string' && node.title ? node.title : i18n.t('editor:history.pageFallback')}`
  if (node.type === 'mention') return `@${typeof node.value === 'string' ? node.value : ''}`
  return (node.children ?? []).map((c) => nodeText(c as AnyNode)).join('')
}

/** One readable line per top-level block. Empty paragraphs are skipped. */
export function contentLines(content: unknown): string[] {
  if (!Array.isArray(content)) return []
  const lines: string[] = []
  for (const raw of content) {
    const node = raw as AnyNode
    const text = nodeText(node).trim()
    if (text) lines.push(text)
    else if (node.type === 'linked_view') lines.push(i18n.t('linkedViews:history.placeholder'))
    else if (node.type && PLACEHOLDERS[node.type]) lines.push(i18n.t(PLACEHOLDERS[node.type], { ns: 'editor' }))
  }
  return lines
}

/** Line diff (longest common subsequence). Removals come before the
 *  additions that replace them, as a reader expects. */
export function diffLines(before: string[], after: string[]): DiffLine[] {
  const n = before.length
  const m = after.length
  // lcs[i][j] = LCS length of before[i..] and after[j..]
  const lcs: number[][] = Array.from({ length: n + 1 }, () => new Array<number>(m + 1).fill(0))
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      lcs[i][j] = before[i] === after[j] ? lcs[i + 1][j + 1] + 1 : Math.max(lcs[i + 1][j], lcs[i][j + 1])
    }
  }
  const out: DiffLine[] = []
  let i = 0
  let j = 0
  while (i < n || j < m) {
    if (i < n && j < m && before[i] === after[j]) {
      out.push({ kind: 'same', text: before[i] })
      i++
      j++
    } else if (i < n && (j >= m || lcs[i + 1][j] >= lcs[i][j + 1])) {
      out.push({ kind: 'removed', text: before[i] })
      i++
    } else {
      out.push({ kind: 'added', text: after[j] })
      j++
    }
  }
  return out
}

/** A property value as a short piece of text. */
export function formatValue(value: unknown): string {
  if (value === null || value === undefined || value === '') return '—'
  if (Array.isArray(value)) return value.map(formatValue).join(', ')
  if (typeof value === 'object') {
    const v = value as Record<string, unknown>
    if (typeof v.start === 'string') return v.end ? `${v.start} → ${String(v.end)}` : v.start
    return JSON.stringify(value)
  }
  return String(value)
}

export interface ValueChange {
  name: string
  before: string
  after: string
}

/** Entry properties whose value differs between two versions. */
export function valueChanges(
  before: Record<string, unknown> | undefined,
  after: Record<string, unknown> | undefined,
): ValueChange[] {
  const a = before ?? {}
  const b = after ?? {}
  const names = [...new Set([...Object.keys(a), ...Object.keys(b)])].sort()
  return names
    .filter((k) => JSON.stringify(a[k] ?? null) !== JSON.stringify(b[k] ?? null))
    .map((name) => ({ name, before: formatValue(a[name]), after: formatValue(b[name]) }))
}

/**
 * The values patch that brings an entry back to `target`: every current
 * cell is set to its old value or cleared. Properties deleted from the
 * database since then are left out — the server would refuse them. So
 * is a readable value over a cell protected since: it stays protected.
 */
export function valuesRestorePatch(
  current: Record<string, unknown> | undefined,
  target: Record<string, unknown> | undefined,
  schemaNames: string[],
): Record<string, unknown> {
  const known = new Set(schemaNames)
  const patch: Record<string, unknown> = {}
  for (const name of known) {
    const now = current?.[name]
    const then = target?.[name]
    if (JSON.stringify(now ?? null) === JSON.stringify(then ?? null)) continue
    if (isProtected(now) && then != null && !isProtected(then)) continue
    patch[name] = then ?? null
  }
  return patch
}

/**
 * The columns a restore may write. Formula and rollup cells are
 * computed on every read and never stored, so a version holds none of
 * them and a restore must not try to write one (databases/compute-columns).
 */
export function restorableColumnNames(schema: readonly Property[]): string[] {
  return schema.filter((p) => !isComputedType(p.type)).map((p) => p.name)
}
