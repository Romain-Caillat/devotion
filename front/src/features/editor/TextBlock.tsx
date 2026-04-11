import { useCallback, useEffect, useRef, useState } from 'react'
import type { Node } from 'prosemirror-model'
import { useProseMirror } from './useProseMirror'
import { richTextToProsemirror, prosemirrorToRichText } from './serialization'
import { schema } from './schema'
import type { Block } from '@/lib/types'
import type { RichTextRun } from '@/lib/types'
import { updateBlock } from '@/lib/api'
import { FloatingToolbar } from './FloatingToolbar'
import './prosemirror.css'

const AUTOSAVE_DELAY = 500

interface TextBlockProps {
  block: Block
  onEnterAtEnd: (blockId: string) => void
  onBackspaceAtStart: (blockId: string) => void
  onFocusRef?: (ref: { focus: () => void }) => void
}

export function TextBlock({
  block,
  onEnterAtEnd,
  onBackspaceAtStart,
  onFocusRef,
}: TextBlockProps) {
  const [editorView, setEditorView] = useState<import('prosemirror-view').EditorView | null>(null)
  const saveTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null)
  const lastSavedRef = useRef<string>('')

  const initialDoc = richTextToProsemirror(
    block.properties.rich_text as RichTextRun[] | undefined,
    schema,
  )

  // Set initial saved state
  useEffect(() => {
    lastSavedRef.current = JSON.stringify(
      block.properties.rich_text ?? [],
    )
  }, []) // eslint-disable-line react-hooks/exhaustive-deps

  const handleUpdate = useCallback(
    (doc: Node) => {
      const richText = prosemirrorToRichText(doc)
      const serialized = JSON.stringify(richText)

      if (serialized === lastSavedRef.current) return

      if (saveTimerRef.current) clearTimeout(saveTimerRef.current)
      saveTimerRef.current = setTimeout(() => {
        updateBlock(block.id, { rich_text: richText })
          .then(() => {
            lastSavedRef.current = serialized
          })
          .catch(() => {
            // Silently retry on next change
          })
      }, AUTOSAVE_DELAY)
    },
    [block.id],
  )

  const handleEnterAtEnd = useCallback(() => {
    onEnterAtEnd(block.id)
  }, [block.id, onEnterAtEnd])

  const handleBackspaceAtStart = useCallback(() => {
    onBackspaceAtStart(block.id)
  }, [block.id, onBackspaceAtStart])

  const { editorRef, viewRef } = useProseMirror({
    initialDoc,
    onUpdate: handleUpdate,
    onEnterAtEnd: handleEnterAtEnd,
    onBackspaceAtStart: handleBackspaceAtStart,
    onViewReady: setEditorView,
  })

  // Expose focus method to parent
  useEffect(() => {
    if (onFocusRef && viewRef.current) {
      onFocusRef({
        focus: () => viewRef.current?.focus(),
      })
    }
  }, [onFocusRef, viewRef])

  // Cleanup timer on unmount
  useEffect(() => {
    return () => {
      if (saveTimerRef.current) clearTimeout(saveTimerRef.current)
    }
  }, [])

  return (
    <div className="text-block relative" data-block-id={block.id}>
      <FloatingToolbar view={editorView} />
      <div ref={editorRef} />
    </div>
  )
}
