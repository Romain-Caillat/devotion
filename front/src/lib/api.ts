import type { Block } from './types'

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
