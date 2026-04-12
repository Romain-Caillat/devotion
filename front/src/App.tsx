import { useCallback, useEffect, useRef, useState } from 'react'
import { BrowserRouter, Route, Routes, useNavigate, useParams } from 'react-router'
import { Sidebar, SidebarToggle } from '@/features/sidebar'
import { PageView } from '@/features/editor'
import { createPage, deleteBlock, duplicatePage, listPageTree, movePage } from '@/lib/api'
import type { Block } from '@/lib/types'
import { FileText, Plus } from 'lucide-react'
import { toast } from 'sonner'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'
import { useFavorites } from '@/lib/useFavorites'
import { useRecentPages } from '@/lib/useRecentPages'
import { SearchPalette } from '@/features/search'
import { TrashView } from '@/features/trash'
import { setMentionablePages } from '@/lib/mentionablePages'

function EmptyState({ onCreatePage }: { onCreatePage: () => void }) {
  return (
    <div className="flex flex-1 items-center justify-center">
      <div className="flex flex-col items-center gap-4 text-center">
        <FileText size={48} className="text-muted-foreground" />
        <div>
          <h2 className="text-xl font-semibold text-foreground">No pages yet</h2>
          <p className="mt-1 text-sm text-muted-foreground">Create your first page to get started</p>
        </div>
        <button
          onClick={onCreatePage}
          className="inline-flex items-center gap-2 rounded-md bg-primary px-4 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90"
        >
          <Plus size={16} />
          Create your first page
        </button>
      </div>
    </div>
  )
}

function Layout() {
  const [pages, setPages] = useState<Block[]>([])
  const [pagesLoading, setPagesLoading] = useState(true)
  const [creating, setCreating] = useState(false)
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false)
  const [loadError, setLoadError] = useState<string | null>(null)
  const [searchOpen, setSearchOpen] = useState(false)
  const navigate = useNavigate()
  const params = useParams()
  const activePageId = params['*']?.replace('page/', '')
  const { favorites, toggleFavorite, isFavorite, removeFavorite } = useFavorites()
  const { recent, track: trackRecent } = useRecentPages()

  // Track recent on active page change
  useEffect(() => {
    if (activePageId) {
      trackRecent(activePageId)
    }
  }, [activePageId, trackRecent])

  // Track whether we've ever successfully loaded pages. The sidebar skeleton
  // should only appear on the very first load — subsequent refreshes (triggered
  // by realtime events, navigation, etc.) should leave the existing tree
  // visible while we refetch in the background. Otherwise the skeleton swap
  // unmounts PageTree and loses its local expanded state.
  const hasLoadedOnceRef = useRef(false)
  const refreshPages = useCallback(() => {
    if (!hasLoadedOnceRef.current) setPagesLoading(true)
    listPageTree()
      .then((p) => {
        setPages(p)
        setLoadError(null)
        hasLoadedOnceRef.current = true
      })
      .catch((e) => setLoadError(e.message ?? 'Failed to load pages'))
      .finally(() => setPagesLoading(false))
  }, [])

  useEffect(() => {
    refreshPages()
  }, [refreshPages])

  // Sync mentionable pages cache for Plate mention picker
  useEffect(() => {
    setMentionablePages(pages)
  }, [pages])

  // Cmd+/ or Ctrl+/ to toggle sidebar; Cmd+K or Ctrl+K to open search
  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      const mod = e.metaKey || e.ctrlKey
      if (mod && e.key === '/') {
        e.preventDefault()
        setSidebarCollapsed((prev) => !prev)
      } else if (mod && (e.key === 'k' || e.key === 'K')) {
        e.preventDefault()
        setSearchOpen((prev) => !prev)
      }
    }
    window.addEventListener('keydown', handler)
    return () => window.removeEventListener('keydown', handler)
  }, [])

  const handleCreatePage = useCallback(async () => {
    if (creating) return
    setCreating(true)
    try {
      const page = await createPage()
      setPages((prev) => [page, ...prev])
      navigate(`/page/${page.id}`)
      toast.success('Page created')
    } catch {
      toast.error('Failed to create page', { duration: Infinity })
    } finally {
      setCreating(false)
    }
  }, [creating, navigate])

  const handleSelectPage = useCallback(
    (id: string) => {
      navigate(`/page/${id}`)
    },
    [navigate],
  )

  const handlePageUpdated = useCallback((updated: Block) => {
    setPages((prev) => prev.map((p) => (p.id === updated.id ? updated : p)))
  }, [])

  const handleMovePage = useCallback(
    async (id: string, parentId: string | null, sortOrder: number) => {
      try {
        const updated = await movePage(id, parentId, sortOrder)
        setPages((prev) =>
          prev.map((p) => (p.id === updated.id ? updated : p)),
        )
      } catch {
        toast.error('Failed to move page', { duration: Infinity })
        refreshPages()
      }
    },
    [refreshPages],
  )

  const handleDeletePage = useCallback(
    async (id: string) => {
      try {
        await deleteBlock(id)
        setPages((prev) => prev.filter((p) => p.id !== id))
        removeFavorite(id)
        if (activePageId === id) {
          navigate('/')
        }
        toast.success('Page moved to trash')
      } catch {
        toast.error('Failed to delete page', { duration: Infinity })
      }
    },
    [activePageId, navigate, removeFavorite],
  )

  const handleDuplicatePage = useCallback(
    async (id: string) => {
      try {
        const copy = await duplicatePage(id)
        setPages((prev) => [...prev, copy])
        toast.success('Page duplicated')
      } catch {
        toast.error('Failed to duplicate page', { duration: Infinity })
      }
    },
    [],
  )

  const handleRenamePage = useCallback(
    (id: string) => {
      navigate(`/page/${id}`)
      // Dispatch after navigation so PageView can pick it up
      setTimeout(() => {
        window.dispatchEvent(
          new CustomEvent('devotion:focus-title', { detail: { pageId: id } }),
        )
      }, 100)
    },
    [navigate],
  )

  const handleToggleCollapse = useCallback(() => {
    setSidebarCollapsed((prev) => !prev)
  }, [])

  // Subscribe to real-time block changes via GraphQL subscription.
  // We only refresh the sidebar on structural changes (INSERT = new page,
  // DELETE = soft-delete to trash). Content UPDATEs fire on every keystroke
  // autosave and don't affect the page tree — refreshing on them would
  // cause constant sidebar re-renders and skeleton flicker.
  //
  // Title updates (the only UPDATE that does affect the sidebar) are handled
  // locally via handlePageUpdated when the current tab is the editor, and
  // by eventual consistency otherwise. A follow-up could add a dedicated
  // "structural change" NOTIFY event to cover that case cleanly.
  const handleBlockChange = useCallback(
    (event: { eventType: string; blockType: string }) => {
      if (event.blockType !== 'page') return
      if (event.eventType === 'INSERT' || event.eventType === 'DELETE') {
        refreshPages()
      }
    },
    [refreshPages],
  )
  useBlockChangeSubscription(handleBlockChange)

  return (
    <div className="flex h-screen bg-background text-foreground">
      <Sidebar
        pages={pages}
        activePage={activePageId}
        collapsed={sidebarCollapsed}
        loading={pagesLoading}
        favorites={favorites}
        recent={recent}
        onCreatePage={handleCreatePage}
        onSelectPage={handleSelectPage}
        onMovePage={handleMovePage}
        onDeletePage={handleDeletePage}
        onDuplicatePage={handleDuplicatePage}
        onToggleFavorite={toggleFavorite}
        isFavorite={isFavorite}
        onRenamePage={handleRenamePage}
        onOpenTrash={() => navigate('/trash')}
        onToggleCollapse={handleToggleCollapse}
      />
      {sidebarCollapsed && <SidebarToggle onClick={handleToggleCollapse} />}
      {loadError && (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">
          <p>{loadError}</p>
        </div>
      )}
      {!loadError && (
        <Routes>
          <Route index element={<EmptyState onCreatePage={handleCreatePage} />} />
          <Route
            path="page/:id"
            element={
              <PageView
                onPageUpdated={handlePageUpdated}
                onPageCreated={(newPage) => {
                  setPages((prev) => [...prev, newPage])
                }}
                pages={pages}
                onSelectPage={handleSelectPage}
              />
            }
          />
          <Route
            path="trash"
            element={
              <TrashView
                onRestored={(page) => {
                  setPages((prev) => [page, ...prev.filter((p) => p.id !== page.id)])
                }}
              />
            }
          />
        </Routes>
      )}
      <SearchPalette
        open={searchOpen}
        onClose={() => setSearchOpen(false)}
        onSelectPage={handleSelectPage}
        recentPages={
          recent
            .map((id) => pages.find((p) => p.id === id))
            .filter((p): p is Block => p !== undefined)
        }
      />
    </div>
  )
}

function App() {
  return (
    <BrowserRouter>
      <Routes>
        <Route path="/*" element={<Layout />} />
      </Routes>
    </BrowserRouter>
  )
}

export default App
