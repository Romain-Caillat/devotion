import { useCallback, useEffect, useState } from 'react'

const STORAGE_KEY = 'devotion:recent-pages'
const MAX_RECENT = 10

function readRecent(): string[] {
  if (typeof window === 'undefined') return []
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY)
    if (!raw) return []
    const parsed = JSON.parse(raw)
    return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === 'string') : []
  } catch {
    return []
  }
}

function writeRecent(ids: string[]): void {
  if (typeof window === 'undefined') return
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(ids))
  } catch {
    // ignore
  }
}

/**
 * Tracks the most recently visited pages in localStorage.
 * Call `track(pageId)` on page navigation to update the list.
 * Returns the last MAX_RECENT unique page IDs in most-recent-first order.
 */
export function useRecentPages() {
  const [recent, setRecent] = useState<string[]>(() => readRecent())

  useEffect(() => {
    const handler = (e: StorageEvent) => {
      if (e.key === STORAGE_KEY) {
        setRecent(readRecent())
      }
    }
    window.addEventListener('storage', handler)
    return () => window.removeEventListener('storage', handler)
  }, [])

  const track = useCallback((pageId: string) => {
    setRecent((prev) => {
      const filtered = prev.filter((id) => id !== pageId)
      const next = [pageId, ...filtered].slice(0, MAX_RECENT)
      writeRecent(next)
      return next
    })
  }, [])

  const clear = useCallback(() => {
    setRecent([])
    writeRecent([])
  }, [])

  return { recent, track, clear }
}
