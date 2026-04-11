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

export interface MarkDef {
  type: string
  attrs?: Record<string, string>
}

export interface RichTextRun {
  type: 'text' | 'paragraph_break'
  text?: string
  marks?: MarkDef[]
}
