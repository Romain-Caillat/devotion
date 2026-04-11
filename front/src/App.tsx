import { useCallback, useEffect, useState } from 'react'
import { BrowserRouter, Route, Routes, useNavigate, useParams } from 'react-router'
import { Sidebar } from '@/features/sidebar'
import { PageView } from '@/features/editor'
import { createPage, listPages } from '@/lib/api'
import type { Block } from '@/lib/types'

function EmptyState({ onCreatePage }: { onCreatePage: () => void }) {
  return (
    <div className="flex flex-1 items-center justify-center">
      <div className="text-center">
        <h2 className="text-xl font-semibold text-foreground">No pages yet</h2>
        <p className="mt-1 text-sm text-muted-foreground">Create your first page to get started</p>
        <button
          onClick={onCreatePage}
          className="mt-4 rounded-md bg-primary px-4 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90"
        >
          Create first page
        </button>
      </div>
    </div>
  )
}

function Layout() {
  const [pages, setPages] = useState<Block[]>([])
  const [creating, setCreating] = useState(false)
  const [loadError, setLoadError] = useState<string | null>(null)
  const navigate = useNavigate()
  const params = useParams()
  const activePageId = params['*']?.replace('page/', '')

  const refreshPages = useCallback(() => {
    listPages()
      .then((p) => {
        setPages(p)
        setLoadError(null)
      })
      .catch((e) => setLoadError(e.message ?? 'Failed to load pages'))
  }, [])

  useEffect(() => {
    refreshPages()
  }, [refreshPages])

  const handleCreatePage = useCallback(async () => {
    if (creating) return
    setCreating(true)
    try {
      const page = await createPage()
      setPages((prev) => [page, ...prev])
      navigate(`/page/${page.id}`)
    } catch {
      // Page creation failed — user can retry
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

  return (
    <div className="flex h-screen bg-background text-foreground">
      <Sidebar
        pages={pages}
        activePage={activePageId}
        onCreatePage={handleCreatePage}
        onSelectPage={handleSelectPage}
      />
      {loadError && (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">
          <p>{loadError}</p>
        </div>
      )}
      {!loadError && (
        <Routes>
          <Route index element={<EmptyState onCreatePage={handleCreatePage} />} />
          <Route path="page/:id" element={<PageView onPageUpdated={handlePageUpdated} />} />
        </Routes>
      )}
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
