import { useCallback, useEffect, useRef, useState } from 'react'
import { listPermissionsByObjectGql } from '@/lib/api'
import type { PermissionTuple } from '@/lib/types'

interface State {
  data: PermissionTuple[] | null
  loading: boolean
  error: Error | null
}

/**
 * Story 4.3 — fetch + refetch helper for the `<ShareDialog>` access
 * list. Refetches on a 5-second interval while the dialog is open
 * (v1 cross-tab grant/revoke sync — a dedicated `permissionChanged`
 * subscription is deferred per the story spec).
 */
export function useShareDialogPermissions(objectId: string | null, open: boolean) {
  const [state, setState] = useState<State>({ data: null, loading: false, error: null })
  const objectRef = useRef(objectId)
  useEffect(() => {
    objectRef.current = objectId
  }, [objectId])

  const fetchOnce = useCallback(async () => {
    const id = objectRef.current
    if (!id) return
    setState((prev) => ({ ...prev, loading: prev.data === null, error: null }))
    try {
      const rows = await listPermissionsByObjectGql(id)
      // Guard against late-arriving fetch responses after the dialog
      // re-opened on a different object — drop if id changed.
      if (objectRef.current !== id) return
      setState({ data: rows, loading: false, error: null })
    } catch (err) {
      setState({ data: null, loading: false, error: err as Error })
    }
  }, [])

  // Initial fetch + 5s poll while dialog is open.
  useEffect(() => {
    if (!open || !objectId) return
    void fetchOnce()
    const handle = window.setInterval(() => {
      void fetchOnce()
    }, 5000)
    return () => window.clearInterval(handle)
  }, [open, objectId, fetchOnce])

  return {
    data: state.data,
    loading: state.loading,
    error: state.error,
    refetch: fetchOnce,
  }
}
