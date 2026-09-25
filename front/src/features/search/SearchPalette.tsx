import { Command } from 'cmdk'
import { useEffect, useRef, useState } from 'react'
import { Database, FileText, LayoutDashboard, Plus, Search } from 'lucide-react'
import { searchPages } from '@/lib/api'
import type { Block } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { BlockIcon } from '@/components/BlockIcon'

interface SearchPaletteProps {
  open: boolean
  onClose: () => void
  // Pass the full Block (not just the id) so callers can branch on
  // `block.type` without a second lookup. Search results can surface
  // pages/collections that aren't in the currently-loaded sidebar tree,
  // so resolving by id against an in-memory list is unreliable.
  onSelectPage: (target: Block) => void
  onCreatePage?: () => void
  onCreateDatabase?: () => void
  /** Story 3.1 — surface "New dashboard" in the Create group. */
  onCreateDashboard?: () => void
  recentPages?: Block[]
}

/**
 * Cmd+K search palette for quickly finding pages by title.
 * Shows recent pages when query is empty, falls back to backend search otherwise.
 */
export function SearchPalette({
  open,
  onClose,
  onSelectPage,
  onCreatePage,
  onCreateDatabase,
  onCreateDashboard,
  recentPages = [],
}: SearchPaletteProps) {
  const [query, setQuery] = useState('')
  const [results, setResults] = useState<Block[]>([])
  const [loading, setLoading] = useState(false)

  // Debounced search on query change
  useEffect(() => {
    if (!open) return
    if (!query.trim()) {
      setResults([])
      return
    }
    setLoading(true)
    const timer = setTimeout(() => {
      searchPages(query)
        .then(setResults)
        .catch(() => setResults([]))
        .finally(() => setLoading(false))
    }, 150)
    return () => clearTimeout(timer)
  }, [query, open])

  // Reset on close
  useEffect(() => {
    if (!open) {
      setQuery('')
      setResults([])
    }
  }, [open])

  // Keep onClose in a ref so the Escape listener effect depends only on
  // `open` — otherwise a parent re-render producing a new onClose identity
  // would re-attach the window listener each time, stacking handlers.
  const onCloseRef = useRef(onClose)
  useEffect(() => {
    onCloseRef.current = onClose
  }, [onClose])

  // Close on Escape
  useEffect(() => {
    if (!open) return
    const handler = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault()
        onCloseRef.current()
      }
    }
    window.addEventListener('keydown', handler)
    return () => window.removeEventListener('keydown', handler)
  }, [open])

  if (!open) return null

  const showRecent = query.trim() === '' && recentPages.length > 0
  const showResults = query.trim() !== '' && results.length > 0
  const showEmpty = query.trim() !== '' && !loading && results.length === 0

  const handleSelect = (page: Block) => {
    onSelectPage(page)
    onClose()
  }

  const handleCreateAction = (action: () => void) => {
    action()
    onClose()
  }

  // Show creation actions when:
  // - the palette is open with no query (alongside Recent), OR
  // - the user typed "new" / "create" (intent-based filter)
  const showCreateActions =
    (onCreatePage != null || onCreateDatabase != null || onCreateDashboard != null) &&
    (query.trim() === '' || /^(new|create)/i.test(query.trim()))

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/50 backdrop-blur-sm pt-[15vh]"
      onClick={onClose}
      role="dialog"
      aria-modal="true"
      aria-label="Search pages"
    >
      <div
        className="w-full max-w-[640px] rounded-lg border border-border bg-popover text-popover-foreground shadow-2xl mx-4"
        onClick={(e) => e.stopPropagation()}
      >
        <Command shouldFilter={false} className="flex flex-col">
          <div className="flex items-center gap-2 border-b border-border px-3 py-2">
            <Search size={16} className="text-muted-foreground" />
            <Command.Input
              autoFocus
              value={query}
              onValueChange={setQuery}
              placeholder="Search pages..."
              className="flex-1 bg-transparent text-sm outline-none placeholder:text-muted-foreground"
            />
            <kbd className="hidden rounded border border-border px-1.5 py-0.5 text-xs text-muted-foreground sm:inline-block">
              esc
            </kbd>
          </div>
          <Command.List className="max-h-[50vh] overflow-y-auto p-1">
            {loading && (
              <div className="px-3 py-6 text-center text-sm text-muted-foreground">Searching…</div>
            )}
            {showEmpty && (
              <div className="px-3 py-6 text-center text-sm text-muted-foreground">
                No pages match "{query}"
              </div>
            )}
            {!loading && query.trim() === '' && recentPages.length === 0 && !showCreateActions && (
              <div className="px-3 py-6 text-center text-sm text-muted-foreground">
                Start typing to search pages…
              </div>
            )}
            {showCreateActions && (
              <Command.Group heading="Create">
                {onCreatePage && (
                  <Command.Item
                    value="new-page"
                    onSelect={() => handleCreateAction(onCreatePage)}
                    className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-sm pointer-coarse:min-h-11 aria-selected:bg-accent aria-selected:text-accent-foreground"
                  >
                    <Plus size={14} className="shrink-0 text-muted-foreground" />
                    <FileText size={14} className="shrink-0 text-muted-foreground" />
                    <span>New page</span>
                  </Command.Item>
                )}
                {onCreateDatabase && (
                  <Command.Item
                    value="new-database"
                    onSelect={() => handleCreateAction(onCreateDatabase)}
                    className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-sm pointer-coarse:min-h-11 aria-selected:bg-accent aria-selected:text-accent-foreground"
                  >
                    <Plus size={14} className="shrink-0 text-muted-foreground" />
                    <Database size={14} className="shrink-0 text-muted-foreground" />
                    <span>New database</span>
                  </Command.Item>
                )}
                {onCreateDashboard && (
                  <Command.Item
                    value="new-dashboard"
                    onSelect={() => handleCreateAction(onCreateDashboard)}
                    className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-sm pointer-coarse:min-h-11 aria-selected:bg-accent aria-selected:text-accent-foreground"
                  >
                    <Plus size={14} className="shrink-0 text-muted-foreground" />
                    <LayoutDashboard size={14} className="shrink-0 text-muted-foreground" />
                    <span>New dashboard</span>
                  </Command.Item>
                )}
              </Command.Group>
            )}
            {showRecent && (
              <Command.Group heading="Recent">
                {recentPages.slice(0, 5).map((page) => (
                  <ResultItem key={page.id} page={page} onSelect={handleSelect} />
                ))}
              </Command.Group>
            )}
            {showResults && (
              <Command.Group heading={`${results.length} result${results.length === 1 ? '' : 's'}`}>
                {results.map((page) => (
                  <ResultItem key={page.id} page={page} onSelect={handleSelect} />
                ))}
              </Command.Group>
            )}
          </Command.List>
        </Command>
      </div>
    </div>
  )
}

function ResultItem({ page, onSelect }: { page: Block; onSelect: (page: Block) => void }) {
  return (
    <Command.Item
      value={page.id}
      onSelect={() => onSelect(page)}
      className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-sm pointer-coarse:min-h-11 aria-selected:bg-accent aria-selected:text-accent-foreground"
    >
      <BlockIcon block={page} />
      <span className="truncate">{blockTitle(page)}</span>
    </Command.Item>
  )
}
