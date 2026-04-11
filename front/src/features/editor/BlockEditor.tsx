import { useCallback, useEffect, useRef, useState } from 'react'
import { createChildBlock, deleteBlock, listChildBlocks } from '@/lib/api'
import type { Block } from '@/lib/types'
import { TextBlock } from './TextBlock'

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
          onFocusRef={handleFocusRef(block.id)}
        />
      ))}
    </div>
  )
}
