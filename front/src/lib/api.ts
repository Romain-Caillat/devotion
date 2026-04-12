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
