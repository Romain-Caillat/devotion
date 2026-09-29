import { Command } from 'cmdk'
import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Database, FileText, LayoutDashboard, Plus, Search, Sparkles } from 'lucide-react'
import { searchPages } from '@/lib/api'
import type { Block } from '@/lib/types'
import { blockTitle } from '@/lib/utils'
import { BlockIcon } from '@/components/BlockIcon'

/** Typing one of these shows the Create group, whatever the language. */
const ENGLISH_CREATE_WORDS = ['new', 'create']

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
  /** global-query/save-global-views — saved views, matched by title on
   *  this list (the sidebar no longer lists them). */
  views?: Block[]
  /** intelligence/answer-questions — "Ask: <query>" opens the answer
   *  panel with the typed text. */
  onAsk?: (question: string) => void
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
  views = [],
  onAsk,
}: SearchPaletteProps) {
  const { t } = useTranslation(['search', 'common'])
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

  const needle = query.trim().toLocaleLowerCase()
  const matchingViews = needle
    ? views.filter((v) => blockTitle(v).toLocaleLowerCase().includes(needle)).slice(0, 5)
    : []
  const showRecent = query.trim() === '' && recentPages.length > 0
  const showResults = query.trim() !== '' && results.length > 0
  const showEmpty = query.trim() !== '' && !loading && results.length === 0 && matchingViews.length === 0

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
  // - the user typed a create word (intent-based filter): the displayed
  //   language's ("nouv", "créer") plus the English ones, always.
  const typed = query.trim().toLocaleLowerCase()
  const createWords = new Set(
    [...t('palette.createKeywords').split(','), ...ENGLISH_CREATE_WORDS].map((w) =>
      w.trim().toLocaleLowerCase(),
    ),
  )
  const showCreateActions =
    (onCreatePage != null || onCreateDatabase != null || onCreateDashboard != null) &&
    (typed === '' || [...createWords].some((w) => w && typed.startsWith(w)))

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/50 backdrop-blur-sm pt-[15vh]"
      onClick={onClose}
      role="dialog"
      aria-modal="true"
      aria-label={t('palette.ariaLabel')}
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
              placeholder={t('palette.placeholder')}
              className="flex-1 bg-transparent text-sm outline-none placeholder:text-muted-foreground"
            />
            <kbd className="hidden rounded border border-border px-1.5 py-0.5 text-xs text-muted-foreground sm:inline-block">
              {t('palette.escapeKey')}
            </kbd>
          </div>
          <Command.List className="max-h-[50vh] overflow-y-auto p-1">
            {loading && (
              <div className="px-3 py-6 text-center text-sm text-muted-foreground">{t('palette.searching')}</div>
            )}
            {showEmpty && (
              <div className="px-3 py-6 text-center text-sm text-muted-foreground">
                {t('palette.noMatch', { query })}
              </div>
            )}
            {!loading && query.trim() === '' && recentPages.length === 0 && !showCreateActions && (
              <div className="px-3 py-6 text-center text-sm text-muted-foreground">
                {t('palette.startTyping')}
              </div>
            )}
            {onAsk && query.trim() !== '' && (
              <Command.Group heading={t('palette.askHeading')}>
                <Command.Item
                  value="ask-devotion"
                  onSelect={() => {
                    onAsk(query.trim())
                    onClose()
                  }}
                  className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-sm pointer-coarse:min-h-11 aria-selected:bg-accent aria-selected:text-accent-foreground"
                >
                  <Sparkles size={14} className="shrink-0 text-muted-foreground" />
                  <span className="truncate">{t('palette.ask', { query: query.trim() })}</span>
                </Command.Item>
              </Command.Group>
            )}
            {showCreateActions && (
              <Command.Group heading={t('palette.createHeading')}>
                {onCreatePage && (
                  <Command.Item
                    value="new-page"
                    onSelect={() => handleCreateAction(onCreatePage)}
                    className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-sm pointer-coarse:min-h-11 aria-selected:bg-accent aria-selected:text-accent-foreground"
                  >
                    <Plus size={14} className="shrink-0 text-muted-foreground" />
                    <FileText size={14} className="shrink-0 text-muted-foreground" />
                    <span>{t('common:create.page')}</span>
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
                    <span>{t('common:create.database')}</span>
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
                    <span>{t('common:create.dashboard')}</span>
                  </Command.Item>
                )}
              </Command.Group>
            )}
            {showRecent && (
              <Command.Group heading={t('palette.recentHeading')}>
                {recentPages.slice(0, 5).map((page) => (
                  <ResultItem key={page.id} page={page} onSelect={handleSelect} />
                ))}
              </Command.Group>
            )}
            {matchingViews.length > 0 && (
              <Command.Group heading={t('palette.viewsHeading')}>
                {matchingViews.map((view) => (
                  <ResultItem key={view.id} page={view} onSelect={handleSelect} />
                ))}
              </Command.Group>
            )}
            {showResults && (
              <Command.Group heading={t('palette.results', { count: results.length })}>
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
