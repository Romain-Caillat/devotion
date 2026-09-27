import { useCallback } from 'react'
import { useStoredIdList } from './useStoredIdList'

const STORAGE_KEY = 'devotion:recent-pages'
const MAX_RECENT = 10

/**
 * The signed-in person's most recently visited pages, most recent
 * first, remembered by this browser (per account, see
 * `useStoredIdList`). Call `track(pageId)` on navigation.
 */
export function useRecentPages(userId: string | null) {
  const [recent, update] = useStoredIdList(STORAGE_KEY, userId)

  const track = useCallback(
    (pageId: string) =>
      update((prev) => [pageId, ...prev.filter((id) => id !== pageId)].slice(0, MAX_RECENT)),
    [update],
  )

  return { recent, track }
}
