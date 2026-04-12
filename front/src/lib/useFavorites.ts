import { useCallback, useEffect, useState } from 'react'

const STORAGE_KEY = 'devotion:favorites'

function readFavorites(): string[] {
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

function writeFavorites(favorites: string[]): void {
  if (typeof window === 'undefined') return
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(favorites))
  } catch {
    // localStorage full or disabled
  }
}

/**
 * Manages the user's favorite pages list in localStorage.
 * Returns the current list, a toggle function, and helpers.
 */
export function useFavorites() {
  const [favorites, setFavorites] = useState<string[]>(() => readFavorites())

  // Listen for storage events from other tabs
  useEffect(() => {
    const handler = (e: StorageEvent) => {
      if (e.key === STORAGE_KEY) {
        setFavorites(readFavorites())
      }
    }
    window.addEventListener('storage', handler)
    return () => window.removeEventListener('storage', handler)
  }, [])

  const toggleFavorite = useCallback((pageId: string) => {
    setFavorites((prev) => {
      const next = prev.includes(pageId)
        ? prev.filter((id) => id !== pageId)
        : [...prev, pageId]
      writeFavorites(next)
      return next
    })
  }, [])

  const isFavorite = useCallback(
    (pageId: string) => favorites.includes(pageId),
    [favorites],
  )

  const removeFavorite = useCallback((pageId: string) => {
    setFavorites((prev) => {
      const next = prev.filter((id) => id !== pageId)
      writeFavorites(next)
      return next
    })
  }, [])

  return { favorites, toggleFavorite, isFavorite, removeFavorite }
}
