import { useCallback, useEffect, useRef, useState } from 'react'
import { createChildBlock, deleteBlock, listChildBlocks, updateBlock } from '@/lib/api'
import type { Block } from '@/lib/types'
import { TextBlock } from './TextBlock'
import type { BlockTypeDefinition } from './blockTypes'

interface BlockEditorProps {
  pageId: string
}

export function BlockEditor({ pageId }: BlockEditorProps) {
  const [blocks, setBlocks] = useState<Block[]>([])
  const [loading, setLoading] = useState(true)
  const focusTargetRef = useRef<string | null>(null)
  const blockFocusRefs = useRef<Map<string, { focus: () => void }>>(new Map())

  useEffect(() => {
    setLoading(true)
    listChildBlocks(pageId)
      .then(async (children) => {
        if (children.length === 0) {
          const newBlock = await createChildBlock(pageId)
          setBlocks([newBlock])
          focusTargetRef.current = newBlock.id
        } else {
          setBlocks(children)
        }
      })
      .catch(() => {
        // Loading error — blocks will be empty
      })
      .finally(() => setLoading(false))
  }, [pageId])

  // Focus the target block after render
  useEffect(() => {
    if (focusTargetRef.current) {
      const ref = blockFocusRefs.current.get(focusTargetRef.current)
      if (ref) {
        // Small delay to let ProseMirror mount
        requestAnimationFrame(() => ref.focus())
        focusTargetRef.current = null
      }
    }
  }, [blocks])

  const handleEnterAtEnd = useCallback(
    async (blockId: string) => {
      try {
        // Find the current block's sort_order to insert after it
        const currentBlock = blocks.find((b) => b.id === blockId)
        const newBlock = await createChildBlock(
          pageId,
          currentBlock?.sortOrder,
        )
        setBlocks((prev) => {
          const idx = prev.findIndex((b) => b.id === blockId)
          const next = [...prev]
          next.splice(idx + 1, 0, newBlock)
          return next
        })
        focusTargetRef.current = newBlock.id
      } catch {
        // Failed to create block
      }
    },
    [pageId, blocks],
  )

  const handleSlashSelect = useCallback(
    async (blockId: string, blockTypeDef: BlockTypeDefinition, deleteSlashText: () => void) => {
      try {
        // Delete the "/" and query text from the editor
        deleteSlashText()

        // If selecting "text" type, just close the menu — block is already text
        if (blockTypeDef.type === 'text') return

        const currentBlock = blocks.find((b) => b.id === blockId)
        const currentIsEmpty =
          currentBlock &&
          (!currentBlock.properties.rich_text ||
            (Array.isArray(currentBlock.properties.rich_text) &&
              currentBlock.properties.rich_text.length === 0))

        if (currentIsEmpty) {
          // Replace empty text block: find the block before it to use as sort anchor
          const idx = blocks.findIndex((b) => b.id === blockId)
          const prevBlock = idx > 0 ? blocks[idx - 1] : null
          const newBlock = await createChildBlock(
            pageId,
            prevBlock?.sortOrder,
            blockTypeDef.type,
          )
          if (blockTypeDef.properties?.level) {
            await updateBlock(newBlock.id, { level: blockTypeDef.properties.level })
            newBlock.properties = { ...newBlock.properties, ...blockTypeDef.properties }
          }
          // Delete old block — if this fails, the new block is still correctly ordered
          deleteBlock(blockId).catch(() => {})
          setBlocks((prev) => {
            const i = prev.findIndex((b) => b.id === blockId)
            const next = [...prev]
            next[i] = newBlock
            return next
          })
          focusTargetRef.current = newBlock.id
        } else {
          // Current block has content — insert new typed block below
          const newBlock = await createChildBlock(
            pageId,
            currentBlock?.sortOrder,
            blockTypeDef.type,
          )
          if (blockTypeDef.properties?.level) {
            await updateBlock(newBlock.id, { level: blockTypeDef.properties.level })
            newBlock.properties = { ...newBlock.properties, ...blockTypeDef.properties }
          }
          setBlocks((prev) => {
            const i = prev.findIndex((b) => b.id === blockId)
            const next = [...prev]
            next.splice(i + 1, 0, newBlock)
            return next
          })
          focusTargetRef.current = newBlock.id
        }
      } catch {
        // Failed to create typed block
      }
    },
    [pageId, blocks],
  )

  const handleBackspaceAtStart = useCallback((blockId: string) => {
    setBlocks((prev) => {
      if (prev.length <= 1) return prev // Keep at least one block
      const idx = prev.findIndex((b) => b.id === blockId)
      if (idx <= 0) return prev
      // Focus previous block
      focusTargetRef.current = prev[idx - 1].id
      // Soft-delete from backend
      deleteBlock(blockId).catch(() => {})
      return prev.filter((b) => b.id !== blockId)
    })
  }, [])

  const handleFocusRef = useCallback(
    (blockId: string) => (ref: { focus: () => void }) => {
      blockFocusRefs.current.set(blockId, ref)
    },
    [],
  )

  if (loading) {
    return (
      <div className="block-editor space-y-4">
        <div className="h-6 w-full animate-pulse rounded bg-muted" />
        <div className="h-6 w-3/4 animate-pulse rounded bg-muted" />
      </div>
    )
  }

  return (
    <div className="block-editor flex flex-col">
      {blocks.map((block) => (
        <TextBlock
          key={block.id}
          block={block}
          onEnterAtEnd={handleEnterAtEnd}
          onBackspaceAtStart={handleBackspaceAtStart}
          onSlashSelect={handleSlashSelect}
          onFocusRef={handleFocusRef(block.id)}
        />
      ))}
    </div>
  )
}
