import { useCallback, useEffect, useRef, useState } from 'react'
import { useParams } from 'react-router'
import { getPage, updateBlock } from '@/lib/api'
import type { Block } from '@/lib/types'

const AUTOSAVE_DELAY = 500

export function PageView() {
  const { id } = useParams<{ id: string }>()
  const [page, setPage] = useState<Block | null>(null)
  const [loading, setLoading] = useState(true)
  const [title, setTitle] = useState('')
  const titleRef = useRef<HTMLInputElement>(null)
  const isNewPage = useRef(false)

  useEffect(() => {
    if (!id) return
    setLoading(true)
    getPage(id)
      .then((p) => {
        setPage(p)
        const t = (p.properties.title as string) || ''
        setTitle(t)
        if (t === 'Untitled' || t === '') {
          isNewPage.current = true
        }
      })
      .finally(() => setLoading(false))
  }, [id])

  useEffect(() => {
    if (isNewPage.current && titleRef.current) {
      titleRef.current.focus()
      titleRef.current.select()
      isNewPage.current = false
    }
  }, [loading])

  const handleTitleChange = useCallback(
    (newTitle: string) => {
      setTitle(newTitle)
    },
    [],
  )

  // Auto-save debounced 500ms
  useEffect(() => {
    if (!id || !page) return
    const currentTitle = title
    if (currentTitle === (page.properties.title as string)) return

    const timer = setTimeout(() => {
      updateBlock(id, { title: currentTitle }).then((updated) => {
        setPage(updated)
      })
    }, AUTOSAVE_DELAY)

    return () => clearTimeout(timer)
  }, [id, title, page])

  if (loading) {
    return (
      <div className="flex-1 p-12">
        <div className="h-10 w-64 animate-pulse rounded bg-muted" />
        <div className="mt-4 h-4 w-96 animate-pulse rounded bg-muted" />
      </div>
    )
  }

  if (!page) {
    return (
      <div className="flex flex-1 items-center justify-center text-muted-foreground">
        Page not found
      </div>
    )
  }

  return (
    <div className="flex-1 overflow-y-auto p-12">
      <input
        ref={titleRef}
        type="text"
        value={title}
        onChange={(e) => handleTitleChange(e.target.value)}
        placeholder="Untitled"
        className="w-full border-none bg-transparent text-4xl font-bold tracking-tight text-foreground outline-none placeholder:text-muted-foreground"
        aria-label="Page title"
      />
      <div className="mt-6 min-h-[200px] text-muted-foreground">
        <p className="text-sm italic">Start typing or press / for commands...</p>
      </div>
    </div>
  )
}
