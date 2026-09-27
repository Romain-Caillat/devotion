import { useCallback } from 'react'
import { useStoredIdList } from './useStoredIdList'

const STORAGE_KEY = 'devotion:favorites'

/**
 * The signed-in person's favorite pages, remembered by this browser
 * (per account, see `useStoredIdList`).
 */
export function useFavorites(userId: string | null) {
  const [favorites, update] = useStoredIdList(STORAGE_KEY, userId)

  const toggleFavorite = useCallback(
    (pageId: string) =>
      update((prev) =>
        prev.includes(pageId) ? prev.filter((id) => id !== pageId) : [...prev, pageId],
      ),
    [update],
  )

  const isFavorite = useCallback((pageId: string) => favorites.includes(pageId), [favorites])

  const removeFavorite = useCallback(
    (pageId: string) => update((prev) => prev.filter((id) => id !== pageId)),
    [update],
  )

  return { favorites, toggleFavorite, isFavorite, removeFavorite }
}
