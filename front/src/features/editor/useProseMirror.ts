import { useEffect, useRef } from 'react'
import { EditorState, type Transaction } from 'prosemirror-state'
import { EditorView } from 'prosemirror-view'
import { keymap } from 'prosemirror-keymap'
import { baseKeymap, toggleMark } from 'prosemirror-commands'
import { history, undo, redo } from 'prosemirror-history'
import type { Node } from 'prosemirror-model'
import { schema } from './schema'

interface UseProseMirrorOptions {
  initialDoc?: Node
  onUpdate?: (doc: Node) => void
  onEnterAtEnd?: () => void
  onBackspaceAtStart?: () => void
  onViewReady?: (view: EditorView) => void
}

export function useProseMirror({
  initialDoc,
  onUpdate,
  onEnterAtEnd,
  onBackspaceAtStart,
  onViewReady,
}: UseProseMirrorOptions = {}) {
  const editorRef = useRef<HTMLDivElement>(null)
  const viewRef = useRef<EditorView | null>(null)

  // Refs for callbacks to avoid recreating the editor on callback changes
  const onUpdateRef = useRef(onUpdate)
  const onEnterAtEndRef = useRef(onEnterAtEnd)
  const onBackspaceAtStartRef = useRef(onBackspaceAtStart)
  onUpdateRef.current = onUpdate
  onEnterAtEndRef.current = onEnterAtEnd
  onBackspaceAtStartRef.current = onBackspaceAtStart

  useEffect(() => {
    if (!editorRef.current) return

    const customKeymap = keymap({
      'Mod-b': toggleMark(schema.marks.bold),
      'Mod-i': toggleMark(schema.marks.italic),
      'Mod-e': toggleMark(schema.marks.code),
      'Mod-z': undo,
      'Mod-Shift-z': redo,
      'Mod-y': redo,
      Enter: (state, _dispatch) => {
        // If at end of doc, signal new block creation
        const { $head } = state.selection
        const atEnd =
          $head.pos === state.doc.content.size - 1 &&
          $head.parent.content.size === 0
        if (atEnd && onEnterAtEndRef.current) {
          onEnterAtEndRef.current()
          return true
        }
        return false // Let baseKeymap handle mid-doc Enter
      },
      Backspace: (state, _dispatch) => {
        const { $head } = state.selection
        if (
          $head.pos === 1 &&
          state.doc.content.size <= 2 &&
          $head.parent.content.size === 0 &&
          onBackspaceAtStartRef.current
        ) {
          onBackspaceAtStartRef.current()
          return true
        }
        return false
      },
    })

    const state = EditorState.create({
      doc: initialDoc ?? schema.node('doc', null, [schema.node('paragraph')]),
      plugins: [customKeymap, history(), keymap(baseKeymap)],
    })

    const view = new EditorView(editorRef.current, {
      state,
      dispatchTransaction(tr: Transaction) {
        const newState = view.state.apply(tr)
        view.updateState(newState)
        if (tr.docChanged) {
          onUpdateRef.current?.(newState.doc)
        }
      },
    })

    viewRef.current = view
    onViewReady?.(view)

    return () => {
      view.destroy()
      viewRef.current = null
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []) // Intentionally empty — editor lives for the component lifetime

  return { editorRef, viewRef }
}
