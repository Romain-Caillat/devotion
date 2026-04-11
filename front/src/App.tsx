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
  const navigate = useNavigate()
  const params = useParams()
  const activePageId = params['*']?.replace('page/', '')

  const refreshPages = useCallback(() => {
    listPages().then(setPages).catch(() => {})
  }, [])

  useEffect(() => {
    refreshPages()
  }, [refreshPages])

  const handleCreatePage = useCallback(async () => {
    const page = await createPage()
    setPages((prev) => [page, ...prev])
    navigate(`/page/${page.id}`)
  }, [navigate])

  const handleSelectPage = useCallback(
    (id: string) => {
      navigate(`/page/${id}`)
    },
    [navigate],
  )

  return (
    <div className="flex h-screen bg-background text-foreground">
      <Sidebar
        pages={pages}
        activePage={activePageId}
        onCreatePage={handleCreatePage}
        onSelectPage={handleSelectPage}
      />
      <Routes>
        <Route index element={<EmptyState onCreatePage={handleCreatePage} />} />
        <Route path="page/:id" element={<PageView />} />
      </Routes>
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
