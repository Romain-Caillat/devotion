import { createContext, useCallback, useContext } from 'react'

/**
 * Set on the guest surface to its share path (`/share/<token>`). An
 * entry then opens inside the share: the `/page/…` route asks a guest to
 * sign in. `null` everywhere else.
 */
export const GuestBaseContext = createContext<string | null>(null)

/** Where the page of a database entry opens from here. */
export function useEntryPath(): (id: string) => string {
  const base = useContext(GuestBaseContext)
  return useCallback((id) => (base ? `${base}/block/${id}` : `/page/${id}`), [base])
}
