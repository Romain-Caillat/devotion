import { useEffect, useRef, useState, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { FileText } from 'lucide-react'
import type { Block } from '@/lib/types'
import { blockTitle } from '@/lib/utils'

interface PagePickerProps {
  pages: Block[]
  position: { top: number; left: number }
  onSelect: (page: Block) => void
  onClose: () => void
  /** Search field placeholder (default: pages). */
  placeholder?: string
  /** Shown when nothing matches (default: pages). */
  emptyLabel?: string
  /** Icon before each result (default: a page). */
  icon?: ReactNode
  /** Title shown for an untitled result. */
  untitledLabel?: string
}

export function PagePicker({
  pages,
  position,
  onSelect,
  onClose,
  placeholder,
  emptyLabel,
  icon,
  untitledLabel,
}: PagePickerProps) {
  const [query, setQuery] = useState('')
  const { t } = useTranslation('editor')
  const [selectedIndex, setSelectedIndex] = useState(0)
  const inputRef = useRef<HTMLInputElement>(null)
  const containerRef = useRef<HTMLDivElement>(null)

  const filtered = pages.filter((p) => {
    const title = blockTitle(p, untitledLabel).toLowerCase()
    return title.includes(query.toLowerCase())
  })

  useEffect(() => {
    inputRef.current?.focus()
  }, [])

  useEffect(() => {
    setSelectedIndex(0)
  }, [query])

  useEffect(() => {
    const handleClickOutside = (e: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        onClose()
      }
    }
    const handleEscape = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose()
    }
    document.addEventListener('mousedown', handleClickOutside)
    document.addEventListener('keydown', handleEscape)
    return () => {
      document.removeEventListener('mousedown', handleClickOutside)
      document.removeEventListener('keydown', handleEscape)
    }
  }, [onClose])

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault()
      setSelectedIndex((i) => Math.min(i + 1, filtered.length - 1))
    } else if (e.key === 'ArrowUp') {
      e.preventDefault()
      setSelectedIndex((i) => Math.max(i - 1, 0))
    } else if (e.key === 'Enter') {
      e.preventDefault()
      if (filtered[selectedIndex]) {
        onSelect(filtered[selectedIndex])
      }
    }
  }

  return (
    <div
      ref={containerRef}
      className="fixed z-50 w-64 rounded-lg border border-border bg-popover shadow-lg"
      style={{ top: position.top, left: position.left }}
    >
      <input
        ref={inputRef}
        type="text"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        onKeyDown={handleKeyDown}
        placeholder={placeholder ?? t('pagePicker.searchPlaceholder')}
        className="w-full border-b border-border bg-transparent px-3 py-2 text-sm outline-none placeholder:text-muted-foreground"
      />
      <div className="max-h-48 overflow-y-auto p-1">
        {filtered.length === 0 ? (
          <p className="px-2 py-3 text-center text-sm text-muted-foreground">
            {emptyLabel ?? t('mention.noPages')}
          </p>
        ) : (
          filtered.map((page, i) => {
            const title = blockTitle(page, untitledLabel)
            return (
              <button
                key={page.id}
                type="button"
                onClick={() => onSelect(page)}
                className={`flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-sm transition-colors ${
                  i === selectedIndex ? 'bg-accent text-accent-foreground' : 'hover:bg-muted'
                }`}
              >
                {icon ?? <FileText size={14} className="shrink-0 text-muted-foreground" />}
                <span className="truncate">{title}</span>
              </button>
            )
          })
        )}
      </div>
    </div>
  )
}
