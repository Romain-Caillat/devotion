import type { Block } from './types'
import { graphqlClient } from './graphql'
import { BLOCK_QUERY, PAGES_QUERY } from './queries'

const API_BASE = '/api'

async function request<T>(url: string, options?: RequestInit): Promise<T> {
  const response = await fetch(`${API_BASE}${url}`, {
    headers: { 'Content-Type': 'application/json' },
    ...options,
  })
  const json = await response.json()
  if (!response.ok) {
    throw new Error(json.error?.message ?? 'Request failed')
  }
  return json.data as T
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
    body: JSON.stringify({ properties }),
  })
}

export function listPages(): Promise<Block[]> {
  return request<Block[]>('/blocks/pages')
}

export async function deleteBlock(id: string): Promise<void> {
  const response = await fetch(`${API_BASE}/blocks/${id}`, { method: 'DELETE' })
  if (!response.ok) {
    const json = await response.json()
    throw new Error(json.error?.message ?? 'Delete failed')
  }
}

export function createChildBlock(
  pageId: string,
  afterSortOrder?: number,
  blockType?: string,
): Promise<Block> {
  const query =
    afterSortOrder != null ? `?after_sort_order=${afterSortOrder}` : ''
  const body = blockType ? JSON.stringify({ type: blockType }) : undefined
  return request<Block>(`/blocks/${pageId}/children${query}`, {
    method: 'POST',
    body,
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
    body: JSON.stringify({ parentId, sortOrder }),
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

export async function permanentDeleteBlock(id: string): Promise<void> {
  const response = await fetch(`${API_BASE}/blocks/${id}/permanent`, { method: 'DELETE' })
  if (!response.ok) {
    const json = await response.json()
    throw new Error(json.error?.message ?? 'Permanent delete failed')
  }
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

export async function uploadFile(file: File): Promise<FileMetadata> {
  const formData = new FormData()
  formData.append('file', file)
  const response = await fetch(`${API_BASE}/files/upload`, {
    method: 'POST',
    body: formData,
  })
  const json = await response.json()
  if (!response.ok) {
    throw new Error(json.error?.message ?? 'Upload failed')
  }
  return json.data as FileMetadata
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
    body: JSON.stringify(body),
  })
}

export function listBlockComments(blockId: string): Promise<Comment[]> {
  return request<Comment[]>(`/comments/block/${blockId}`)
}

export function updateComment(id: string, content: unknown): Promise<Comment> {
  return request<Comment>(`/comments/${id}`, {
    method: 'PATCH',
    body: JSON.stringify({ content }),
  })
}

export function resolveDiscussion(discussionId: string, resolved: boolean): Promise<{ updated: number }> {
  return request<{ updated: number }>(`/comments/discussion/${discussionId}/resolve`, {
    method: 'PATCH',
    body: JSON.stringify({ resolved }),
  })
}

export async function deleteComment(id: string): Promise<void> {
  const response = await fetch(`${API_BASE}/comments/${id}`, { method: 'DELETE' })
  if (!response.ok) {
    const json = await response.json()
    throw new Error(json.error?.message ?? 'Delete comment failed')
  }
}
