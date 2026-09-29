import { apiRequest } from './api'
import type { StreamModel } from './llm'
import type { Block } from './types'

/**
 * capture/photograph-documents — a photo or PDF read by the person's
 * documents model, proposed as an entry, then confirmed. Three calls so
 * the screen can say where it is: send, read, confirm.
 */

export type Confidence = 'sure' | 'unsure'
export type OfferedColumnType = 'text' | 'number' | 'date' | 'boolean' | 'select' | 'multi-select'

export interface OfferedColumn {
  name: string
  type: OfferedColumnType
  options?: string[]
}

/** A database the person may write, as offered to the model. */
export interface OfferedDatabase {
  id: string
  name: string
  columns: OfferedColumn[]
  autoCreate: boolean
}

export interface DocumentProposal {
  databaseId: string
  databaseConfidence: Confidence
  title: string
  titleConfidence: Confidence
  values: Record<string, unknown>
  /** Per column; a column listed `unsure` without a value is one the
   *  model's answer did not fit (not an option, not a date). */
  confidence: Record<string, Confidence>
  summary: string
  reason: string
}

export interface ReceivedDocument {
  captureId: string
  /** The kept original, with a short-lived address to preview it. */
  file: { id: string; filename: string; mimeType: string; signedUrl: string }
  model: StreamModel
}

export interface DocumentReading {
  proposal: DocumentProposal
  databases: OfferedDatabase[]
  model: StreamModel
  /** Set when the database files documents alone and everything was sure. */
  entry: Block | null
}

/** Formats a documents model reads. */
export const DOCUMENT_ACCEPT = 'image/jpeg,image/png,image/webp,image/gif,application/pdf'

export function sendDocument(file: File, signal?: AbortSignal): Promise<ReceivedDocument> {
  const form = new FormData()
  form.append('file', file)
  return apiRequest<ReceivedDocument>('/documents', { method: 'POST', body: form, signal })
}

export function readDocument(captureId: string, signal?: AbortSignal): Promise<DocumentReading> {
  return apiRequest<DocumentReading>(`/documents/${captureId}/read`, { method: 'POST', signal })
}

export interface ConfirmDocumentInput {
  databaseId: string
  title: string
  values: Record<string, unknown>
  /** Client-chosen entry id: a repeated confirm returns the same entry. */
  id: string
}

export function confirmDocument(captureId: string, input: ConfirmDocumentInput): Promise<Block> {
  return apiRequest<Block>(`/documents/${captureId}/confirm`, { method: 'POST', body: { ...input } })
}

/** Whether documents read for this database become entries alone when everything is sure. */
export function documentAutoCreate(collection: Pick<Block, 'properties'>): boolean {
  return collection.properties.documentAutoCreate === true
}

export function setDocumentAutoCreate(collectionId: string, enabled: boolean): Promise<Block> {
  return apiRequest<Block>(`/blocks/${collectionId}/document-auto-create`, {
    method: 'PUT',
    body: { documentAutoCreate: enabled },
  })
}

/**
 * The values of `from` kept for `to`'s columns (same name, any case),
 * when the person switches database on the validation screen.
 */
export function carryValues(
  values: Record<string, unknown>,
  to: OfferedDatabase,
): Record<string, unknown> {
  const out: Record<string, unknown> = {}
  for (const col of to.columns) {
    const key = Object.keys(values).find((k) => k.toLowerCase() === col.name.toLowerCase())
    if (key === undefined) continue
    const v = values[key]
    if (col.type === 'select' && col.options?.length && !col.options.includes(String(v))) continue
    out[col.name] = v
  }
  return out
}

/** Values as the server takes them: empty fields left out. */
export function valuesToSend(values: Record<string, unknown>, db: OfferedDatabase): Record<string, unknown> {
  const out: Record<string, unknown> = {}
  for (const col of db.columns) {
    const v = values[col.name]
    if (v === undefined || v === null || v === '' || (Array.isArray(v) && v.length === 0)) continue
    if (col.type === 'number') {
      const n = typeof v === 'number' ? v : Number(String(v).replace(',', '.'))
      if (Number.isFinite(n)) out[col.name] = n
      continue
    }
    if (col.type === 'date') {
      const day = String(v).slice(0, 10)
      if (/^\d{4}-\d{2}-\d{2}$/.test(day)) out[col.name] = `${day}T00:00:00Z`
      continue
    }
    // A value carried over from a number column into a text one.
    out[col.name] = col.type === 'text' ? String(v) : v
  }
  return out
}
