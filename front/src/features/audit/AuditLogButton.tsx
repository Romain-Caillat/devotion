import { useEffect, useState } from 'react'
import { ScrollText } from 'lucide-react'
import { listAuditEvents } from '@/lib/api'

/**
 * access/build-audit-log — sidebar entry to the audit log, shown only
 * to administrators. The server is the judge: the entry appears once a
 * one-row read of the log succeeds (anyone else gets 404).
 */
export function AuditLogButton({ onOpen }: { onOpen: () => void }) {
  const [allowed, setAllowed] = useState(false)

  useEffect(() => {
    let cancelled = false
    listAuditEvents({ limit: 1 })
      .then(() => {
        if (!cancelled) setAllowed(true)
      })
      .catch(() => {
        if (!cancelled) setAllowed(false)
      })
    return () => {
      cancelled = true
    }
  }, [])

  if (!allowed) return null
  return (
    <button
      type="button"
      onClick={onOpen}
      className="flex w-full items-center gap-1.5 rounded px-2 py-1 text-left text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
    >
      <ScrollText size={14} aria-hidden />
      <span className="truncate">Audit log</span>
    </button>
  )
}
