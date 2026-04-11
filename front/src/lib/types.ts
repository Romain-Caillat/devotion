export interface Block {
  id: string
  type: string
  parentId: string | null
  sortOrder: number
  version: number
  properties: Record<string, unknown>
  encryptionTier: number
  alive: boolean
  createdBy: string | null
  updatedBy: string | null
  createdAt: string
  updatedAt: string
}
