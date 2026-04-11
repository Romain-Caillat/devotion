import { useCallback, useEffect, useRef, useState } from 'react'
import { useParams } from 'react-router'
import { getPage, updateBlock } from '@/lib/api'
import type { Block } from '@/lib/types'
import { PlateEditor } from './PlateEditor'
import type { Value } from 'platejs'

const AUTOSAVE_DELAY = 500

interface PageViewProps {
  onPageUpdated?: (block: Block) => void
}

export function PageView({ onPageUpdated }: PageViewProps) {
  const { id } = useParams<{ id: string }>()
  const [page, setPage] = useState<Block | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [title, setTitle] = useState('')
  const titleRef = useRef<HTMLInputElement>(null)
  const isNewPage = useRef(false)
  const lastSavedTitle = useRef('')

  useEffect(() => {
    if (!id) return
    setLoading(true)
    setError(null)
    getPage(id)
      .then((p) => {
        setPage(p)
        const t = (p.properties.title as string) || ''
        setTitle(t)
        lastSavedTitle.current = t
        if (t === 'Untitled' || t === '') {
          isNewPage.current = true
        }
      })
      .catch((e) => setError(e.message ?? 'Failed to load page'))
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

  // Auto-save debounced 500ms — uses lastSavedTitle ref to avoid re-trigger loop
  useEffect(() => {
    if (!id || !page) return
    const currentTitle = title
    if (currentTitle === lastSavedTitle.current) return

    const timer = setTimeout(() => {
      updateBlock(id, { title: currentTitle })
        .then((updated) => {
          lastSavedTitle.current = currentTitle
          setPage(updated)
          onPageUpdated?.(updated)
        })
        .catch(() => {
          // Silently retry on next keystroke — no user disruption for transient errors
        })
    }, AUTOSAVE_DELAY)

    return () => clearTimeout(timer)
  }, [id, title]) // eslint-disable-line react-hooks/exhaustive-deps

  if (loading) {
    return (
      <div className="flex-1 p-12">
        <div className="h-10 w-64 animate-pulse rounded bg-muted" />
        <div className="mt-4 h-4 w-96 animate-pulse rounded bg-muted" />
      </div>
    )
  }

  if (error) {
    return (
      <div className="flex flex-1 items-center justify-center text-muted-foreground">
        <p>{error}</p>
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
    <div className="flex-1 overflow-y-auto px-4 py-8 md:px-12 md:py-12">
      <div className="mx-auto max-w-[720px]">
        <input
          ref={titleRef}
          type="text"
          value={title}
          onChange={(e) => handleTitleChange(e.target.value)}
          placeholder="Untitled"
          className="w-full border-none bg-transparent text-4xl font-bold tracking-tight text-foreground outline-none placeholder:text-muted-foreground"
          aria-label="Page title"
        />
        <div className="mt-6 min-h-[200px]">
          <PlateEditor
            key={id}
            pageId={id!}
            initialContent={Array.isArray(page.properties.content) ? page.properties.content as Value : undefined}
          />
        </div>
      </div>
    </div>
  )
}
