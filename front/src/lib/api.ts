import type { Block } from './types'
import { graphqlClient } from './graphql'
import { BLOCK_QUERY, PAGES_QUERY } from './queries'

const API_BASE = '/api'

interface RequestOptions extends Omit<RequestInit, 'body'> {
  /**
   * Body to send. Plain objects / arrays are JSON.stringified automatically
   * and `Content-Type: application/json` is added. Pass a `FormData` or
   * `Blob` instance to send a multipart / binary body (the browser sets
   * the appropriate Content-Type with boundary).
   */
  body?: BodyInit | Record<string, unknown> | unknown[] | null
}

/**
 * Canonical wrapper around fetch for the Devotion REST API.
 *
 * Behaviors:
 *   - Prepends `/api` to the url
 *   - Adds `Content-Type: application/json` ONLY when the body is a plain
 *     object/array (so FormData uploads work correctly)
 *   - Unwraps the `{data: ...}` envelope on success and returns `data` typed
 *     as `T`
 *   - Throws an `Error` with the server's `error.message` on non-2xx
 *   - Returns `undefined as T` for 204 No Content responses
 */
async function request<T>(url: string, options: RequestOptions = {}): Promise<T> {
  const { body: rawBody, headers: rawHeaders, ...rest } = options
  const headers = new Headers(rawHeaders)
  let body: BodyInit | null | undefined

  if (rawBody == null) {
    body = rawBody as null | undefined
  } else if (
    rawBody instanceof FormData ||
    rawBody instanceof Blob ||
    rawBody instanceof ArrayBuffer ||
    rawBody instanceof URLSearchParams ||
    typeof rawBody === 'string'
  ) {
    body = rawBody as BodyInit
  } else {
    body = JSON.stringify(rawBody)
    if (!headers.has('Content-Type')) {
      headers.set('Content-Type', 'application/json')
    }
  }

  const response = await fetch(`${API_BASE}${url}`, { ...rest, headers, body })

  if (response.status === 204) {
    return undefined as T
  }

  // Try to parse JSON. Error responses always have a JSON body; success
  // responses have one too except for 204 handled above.
  const json = await response.json().catch(() => null)
  if (!response.ok) {
    const message = json?.error?.message ?? `Request failed (${response.status})`
    throw new Error(message)
  }
  return (json?.data ?? (json as unknown)) as T
}

export function createPage(): Promise<Block> {
  return request<Block>('/blocks/pages', { method: 'POST' })
}

export function getPage(id: string): Promise<Block> {
  return request<Block>(`/blocks/${id}`)
}

export function updateBlock(
  id: string,
  properties: Record<string, unknown>,
): Promise<Block> {
  return request<Block>(`/blocks/${id}`, {
    method: 'PATCH',
    body: { properties },
  })
}

export function listPages(): Promise<Block[]> {
  return request<Block[]>('/blocks/pages')
}

export function deleteBlock(id: string): Promise<void> {
  return request<void>(`/blocks/${id}`, { method: 'DELETE' })
}

export function createChildBlock(
  pageId: string,
  afterSortOrder?: number,
  blockType?: string,
): Promise<Block> {
  const query =
    afterSortOrder != null ? `?after_sort_order=${afterSortOrder}` : ''
  return request<Block>(`/blocks/${pageId}/children${query}`, {
    method: 'POST',
    body: blockType ? { type: blockType } : null,
  })
}

export function listChildBlocks(pageId: string): Promise<Block[]> {
  return request<Block[]>(`/blocks/${pageId}/children`)
}

export function listPageTree(): Promise<Block[]> {
  return request<Block[]>('/blocks/pages/tree')
}

// GraphQL query functions
export async function getBlockGql(id: string): Promise<Block> {
  const result = await graphqlClient.query(BLOCK_QUERY, { id }).toPromise()
  if (result.error) throw new Error(result.error.message)
  if (!result.data?.block) throw new Error('Block not found')
  return result.data.block as Block
}

export async function getPageTreeGql(): Promise<Block[]> {
  const result = await graphqlClient.query(PAGES_QUERY, {}).toPromise()
  if (result.error) throw new Error(result.error.message)
  return (result.data?.pages ?? []) as Block[]
}

export function movePage(
  id: string,
  parentId: string | null,
  sortOrder: number,
): Promise<Block> {
  return request<Block>(`/blocks/${id}/move`, {
    method: 'PATCH',
    body: { parentId, sortOrder },
  })
}

export function duplicatePage(id: string): Promise<Block> {
  return request<Block>(`/blocks/${id}/duplicate`, { method: 'POST' })
}

export function deletePage(id: string): Promise<void> {
  return deleteBlock(id)
}

export function searchPages(query: string): Promise<Block[]> {
  const q = encodeURIComponent(query)
  return request<Block[]>(`/blocks/pages/search?q=${q}`)
}

export function listTrashedPages(): Promise<Block[]> {
  return request<Block[]>('/blocks/trash')
}

export function restorePage(id: string): Promise<Block> {
  return request<Block>(`/blocks/${id}/restore`, { method: 'POST' })
}

export function permanentDeleteBlock(id: string): Promise<void> {
  return request<void>(`/blocks/${id}/permanent`, { method: 'DELETE' })
}

export interface UnfurlResult {
  url: string
  title: string | null
  description: string | null
  image: string | null
  favicon: string | null
  siteName: string | null
}

export function unfurlUrl(url: string): Promise<UnfurlResult> {
  return request<UnfurlResult>(`/unfurl?url=${encodeURIComponent(url)}`)
}

export interface FileMetadata {
  id: string
  filename: string
  mimeType: string
  sizeBytes: number
  storagePath: string
  uploadedBy: string | null
  createdAt: string
}

export function uploadFile(file: File): Promise<FileMetadata> {
  const formData = new FormData()
  formData.append('file', file)
  return request<FileMetadata>('/files/upload', {
    method: 'POST',
    body: formData,
  })
}

export function fileUrl(id: string): string {
  return `${API_BASE}/files/${id}`
}

export interface Comment {
  id: string
  blockId: string
  discussionId: string
  parentId: string | null
  content: unknown
  authorId: string | null
  isResolved: boolean
  isEdited: boolean
  createdAt: string
  updatedAt: string
}

export function createComment(body: {
  blockId: string
  discussionId: string
  parentId?: string | null
  content: unknown
}): Promise<Comment> {
  return request<Comment>('/comments', {
    method: 'POST',
    body,
  })
}

export function listBlockComments(blockId: string): Promise<Comment[]> {
  return request<Comment[]>(`/comments/block/${blockId}`)
}

export function updateComment(id: string, content: unknown): Promise<Comment> {
  return request<Comment>(`/comments/${id}`, {
    method: 'PATCH',
    body: { content },
  })
}

export function resolveDiscussion(
  discussionId: string,
  resolved: boolean,
): Promise<{ updated: number }> {
  return request<{ updated: number }>(
    `/comments/discussion/${discussionId}/resolve`,
    {
      method: 'PATCH',
      body: { resolved },
    },
  )
}

export function deleteComment(id: string): Promise<void> {
  return request<void>(`/comments/${id}`, { method: 'DELETE' })
}
