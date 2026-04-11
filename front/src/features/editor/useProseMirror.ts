import { useEffect, useRef, useState, useCallback } from 'react'
import { EditorState, type Transaction } from 'prosemirror-state'
import { EditorView } from 'prosemirror-view'
import { keymap } from 'prosemirror-keymap'
import { baseKeymap, toggleMark } from 'prosemirror-commands'
import { history, undo, redo } from 'prosemirror-history'
import type { Node } from 'prosemirror-model'
import { schema } from './schema'

export interface SlashMenuState {
  active: boolean
  query: string
  position: { top: number; left: number }
  from: number
}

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
  const [slashMenu, setSlashMenu] = useState<SlashMenuState | null>(null)
  const slashMenuRef = useRef<SlashMenuState | null>(null)

  // Refs for callbacks to avoid recreating the editor on callback changes
  const onUpdateRef = useRef(onUpdate)
  const onEnterAtEndRef = useRef(onEnterAtEnd)
  const onBackspaceAtStartRef = useRef(onBackspaceAtStart)
  onUpdateRef.current = onUpdate
  onEnterAtEndRef.current = onEnterAtEnd
  onBackspaceAtStartRef.current = onBackspaceAtStart

  const closeSlashMenu = useCallback(() => {
    slashMenuRef.current = null
    setSlashMenu(null)
  }, [])

  const deleteSlashText = useCallback(() => {
    const view = viewRef.current
    const menu = slashMenuRef.current
    if (!view || !menu) return
    const { state } = view
    const cursorPos = state.selection.head
    if (menu.from < cursorPos) {
      const tr = state.tr.delete(menu.from, cursorPos)
      view.dispatch(tr)
    }
    closeSlashMenu()
  }, [closeSlashMenu])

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
        // If slash menu is active, don't handle Enter (let SlashCommandMenu handle it)
        if (slashMenuRef.current) return true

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
        // If slash menu is active, check if we're deleting the "/"
        if (slashMenuRef.current) {
          const cursorPos = state.selection.head
          if (cursorPos <= slashMenuRef.current.from + 1) {
            closeSlashMenu()
            return false // Let default backspace handle deleting the character
          }
        }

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
      handleKeyDown(_view, event) {
        // When slash menu is active, block ProseMirror from handling navigation keys
        // The SlashCommandMenu captures these via document-level listener
        if (slashMenuRef.current) {
          if (event.key === 'ArrowUp' || event.key === 'ArrowDown' || event.key === 'Enter') {
            return true
          }
        }
        return false
      },
      dispatchTransaction(tr: Transaction) {
        const newState = view.state.apply(tr)
        view.updateState(newState)
        if (tr.docChanged) {
          onUpdateRef.current?.(newState.doc)

          // Update slash menu query if active
          if (slashMenuRef.current) {
            const { from } = slashMenuRef.current
            const cursorPos = newState.selection.head
            const docSize = newState.doc.content.size
            if (cursorPos <= from || from + 1 > docSize || cursorPos > docSize) {
              // Cursor before slash, or positions out of bounds (e.g. after undo) — close menu
              slashMenuRef.current = null
              setSlashMenu(null)
            } else {
              // Verify the "/" is still at the expected position
              const charAtFrom = newState.doc.textBetween(from, from + 1, '')
              if (charAtFrom !== '/') {
                // Slash was removed (undo, external edit) — close menu
                slashMenuRef.current = null
                setSlashMenu(null)
              } else {
                const textAfterSlash = newState.doc.textBetween(from + 1, cursorPos, '')
                const updated: SlashMenuState = {
                  ...slashMenuRef.current,
                  query: textAfterSlash,
                }
                slashMenuRef.current = updated
                setSlashMenu(updated)
              }
            }
          }
        }
      },
      handleTextInput(view, from, _to, text) {
        if (text === '/' && !slashMenuRef.current) {
          // Check if "/" is at start of empty paragraph or after whitespace
          const $pos = view.state.doc.resolve(from)
          const textBefore = $pos.parent.textBetween(0, $pos.parentOffset, '')
          if (textBefore.length === 0 || textBefore.endsWith(' ')) {
            const coords = view.coordsAtPos(from)
            const menuState: SlashMenuState = {
              active: true,
              query: '',
              position: { top: coords.bottom + 4, left: coords.left },
              from,
            }
            slashMenuRef.current = menuState
            setSlashMenu(menuState)
          }
        }
        return false // Let ProseMirror handle the actual text insertion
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

  return { editorRef, viewRef, slashMenu, closeSlashMenu, deleteSlashText }
}
