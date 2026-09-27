import { useCallback, useEffect, useState } from 'react'

/**
 * access/account-menu — a list of block ids this browser remembers for
 * one account (favorites, recent pages). A household shares a browser:
 * the list is stored under the signed-in person's id, so the next
 * account never sees it. Nothing is read or written while signed out.
 *
 * Lists written before they were kept per account (one key for the
 * whole browser) go to the first person who signs in, once.
 */
function keyOf(base: string, userId: string): string {
  return `${base}:${userId}`
}

function parse(raw: string | null): string[] | null {
  if (!raw) return null
  try {
    const parsed: unknown = JSON.parse(raw)
    return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === 'string') : null
  } catch {
    return null
  }
}

function read(base: string, userId: string | null): string[] {
  if (!userId || typeof window === 'undefined') return []
  try {
    const own = parse(window.localStorage.getItem(keyOf(base, userId)))
    if (own) return own
    const legacy = parse(window.localStorage.getItem(base))
    if (!legacy) return []
    window.localStorage.setItem(keyOf(base, userId), JSON.stringify(legacy))
    window.localStorage.removeItem(base)
    return legacy
  } catch {
    return []
  }
}

function write(base: string, userId: string | null, ids: string[]): void {
  if (!userId || typeof window === 'undefined') return
  try {
    window.localStorage.setItem(keyOf(base, userId), JSON.stringify(ids))
  } catch {
    // localStorage full or disabled
  }
}

/** The list for `userId`, kept in sync with other tabs. */
export function useStoredIdList(base: string, userId: string | null) {
  const [state, setState] = useState(() => ({ userId, ids: read(base, userId) }))
  // Another account signed in (or the session was restored after the
  // first render): show its own list, never the previous one.
  let current = state
  if (state.userId !== userId) {
    current = { userId, ids: read(base, userId) }
    setState(current)
  }

  useEffect(() => {
    if (!userId) return
    const handler = (e: StorageEvent) => {
      if (e.key === keyOf(base, userId)) setState({ userId, ids: read(base, userId) })
    }
    window.addEventListener('storage', handler)
    return () => window.removeEventListener('storage', handler)
  }, [base, userId])

  const update = useCallback(
    (change: (prev: string[]) => string[]) => {
      setState((prev) => {
        if (prev.userId !== userId) return prev
        const next = change(prev.ids)
        write(base, userId, next)
        return { userId, ids: next }
      })
    },
    [base, userId],
  )

  return [current.ids, update] as const
}
