import { useCallback, useEffect, useRef, useState } from 'react'
import type { EditorView } from 'prosemirror-view'
import { toggleMark } from 'prosemirror-commands'
import { schema } from './schema'
import { Bold, Italic, Code, Link } from 'lucide-react'

interface FloatingToolbarProps {
  view: EditorView | null
}

export function FloatingToolbar({ view }: FloatingToolbarProps) {
  const [visible, setVisible] = useState(false)
  const [position, setPosition] = useState({ top: 0, left: 0 })
  const [linkMode, setLinkMode] = useState(false)
  const [linkUrl, setLinkUrl] = useState('')
  const toolbarRef = useRef<HTMLDivElement>(null)
  const linkInputRef = useRef<HTMLInputElement>(null)

  const updatePosition = useCallback(() => {
    if (!view) return

    const { state } = view
    const { from, to, empty } = state.selection

    if (empty || !view.hasFocus()) {
      setVisible(false)
      setLinkMode(false)
      return
    }

    setVisible(true)

    const start = view.coordsAtPos(from)
    const end = view.coordsAtPos(to)
    const editorRect = view.dom.getBoundingClientRect()

    const left = (start.left + end.left) / 2 - editorRect.left
    const top = start.top - editorRect.top - 44

    setPosition({ top, left })
  }, [view])

  useEffect(() => {
    if (!view) return

    const handleSelectionChange = () => {
      requestAnimationFrame(updatePosition)
    }

    // Listen for selection changes on the document
    document.addEventListener('selectionchange', handleSelectionChange)

    return () => {
      document.removeEventListener('selectionchange', handleSelectionChange)
    }
  }, [view, updatePosition])

  const runCommand = useCallback(
    (markType: keyof typeof schema.marks) => {
      if (!view) return
      const cmd = toggleMark(schema.marks[markType])
      cmd(view.state, view.dispatch)
      view.focus()
    },
    [view],
  )

  const isMarkActive = useCallback(
    (markType: keyof typeof schema.marks) => {
      if (!view) return false
      const { state } = view
      const { from, $from, to, empty } = state.selection
      const type = schema.marks[markType]
      if (empty) {
        return !!type.isInSet(state.storedMarks || $from.marks())
      }
      return state.doc.rangeHasMark(from, to, type)
    },
    [view],
  )

  const handleLinkSubmit = useCallback(() => {
    if (!view || !linkUrl.trim()) {
      setLinkMode(false)
      setLinkUrl('')
      return
    }
    // Sanitize: only allow http, https, mailto protocols
    const url = linkUrl.trim()
    if (!/^https?:\/\/|^mailto:/i.test(url)) {
      setLinkMode(false)
      setLinkUrl('')
      return
    }
    const { from, to } = view.state.selection
    const mark = schema.marks.link.create({ href: url })
    const tr = view.state.tr.addMark(from, to, mark)
    view.dispatch(tr)
    view.focus()
    setLinkMode(false)
    setLinkUrl('')
  }, [view, linkUrl])

  const handleLinkClick = useCallback(() => {
    if (!view) return
    if (isMarkActive('link')) {
      // Remove link
      runCommand('link')
      return
    }
    setLinkMode(true)
    requestAnimationFrame(() => linkInputRef.current?.focus())
  }, [view, isMarkActive, runCommand])

  if (!visible) return null

  const btnClass = (active: boolean) =>
    `p-1.5 rounded transition-colors ${
      active
        ? 'bg-accent text-accent-foreground'
        : 'text-foreground hover:bg-muted'
    }`

  return (
    <div
      ref={toolbarRef}
      className="floating-toolbar absolute z-50 flex items-center gap-0.5 rounded-lg border border-border bg-background px-1 py-0.5 shadow-md"
      style={{ top: position.top, left: position.left, transform: 'translateX(-50%)' }}
      role="toolbar"
      aria-label="Text formatting"
      onMouseDown={(e) => e.preventDefault()}
    >
      {linkMode ? (
        <form
          className="flex items-center gap-1"
          onSubmit={(e) => {
            e.preventDefault()
            handleLinkSubmit()
          }}
        >
          <input
            ref={linkInputRef}
            type="url"
            value={linkUrl}
            onChange={(e) => setLinkUrl(e.target.value)}
            placeholder="https://..."
            className="h-7 w-48 rounded border border-border bg-background px-2 text-sm outline-none focus:border-accent"
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                setLinkMode(false)
                setLinkUrl('')
                view?.focus()
              }
            }}
          />
          <button
            type="submit"
            className="rounded bg-accent px-2 py-1 text-xs text-accent-foreground"
          >
            OK
          </button>
        </form>
      ) : (
        <>
          <button
            type="button"
            className={btnClass(isMarkActive('bold'))}
            onClick={() => runCommand('bold')}
            aria-label="Bold"
            aria-pressed={isMarkActive('bold')}
          >
            <Bold size={16} />
          </button>
          <button
            type="button"
            className={btnClass(isMarkActive('italic'))}
            onClick={() => runCommand('italic')}
            aria-label="Italic"
            aria-pressed={isMarkActive('italic')}
          >
            <Italic size={16} />
          </button>
          <button
            type="button"
            className={btnClass(isMarkActive('code'))}
            onClick={() => runCommand('code')}
            aria-label="Code"
            aria-pressed={isMarkActive('code')}
          >
            <Code size={16} />
          </button>
          <button
            type="button"
            className={btnClass(isMarkActive('link'))}
            onClick={handleLinkClick}
            aria-label="Link"
            aria-pressed={isMarkActive('link')}
          >
            <Link size={16} />
          </button>
        </>
      )}
    </div>
  )
}
