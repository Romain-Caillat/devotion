import { useEffect, useState } from 'react'
import { RefreshCw } from 'lucide-react'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import {
  getSemanticIndexStatus,
  rebuildSemanticIndex,
  type SemanticIndexStatus,
} from '@/lib/api'
import { errorMessage } from '@/lib/utils'

const POLL_MS = 1000

/**
 * global-query/rebuild-index — sidebar entry that rebuilds the index
 * used to search across every database, with its progress. The index
 * is derived from the data, so a rebuild never loses anything and the
 * app stays usable while it runs.
 */
export function RebuildIndexButton() {
  const [open, setOpen] = useState(false)
  const [status, setStatus] = useState<SemanticIndexStatus | null>(null)
  const [error, setError] = useState<string | null>(null)

  const running = status?.running ?? false

  // Follow a running rebuild while the dialog is open: one read per
  // tick, the next tick scheduled by the status it returns.
  useEffect(() => {
    if (!open || !running) return
    let cancelled = false
    const timer = setTimeout(() => {
      getSemanticIndexStatus()
        .then((s) => !cancelled && setStatus(s))
        .catch((e) => !cancelled && setError(errorMessage(e, 'Could not read the progress')))
    }, POLL_MS)
    return () => {
      cancelled = true
      clearTimeout(timer)
    }
  }, [open, running, status])

  async function openDialog() {
    setOpen(true)
    setError(null)
    try {
      setStatus(await getSemanticIndexStatus())
    } catch (e) {
      setError(errorMessage(e, 'Could not read the index status'))
    }
  }

  async function start() {
    setError(null)
    try {
      setStatus(await rebuildSemanticIndex())
    } catch (e) {
      setError(errorMessage(e, 'Could not start the rebuild'))
    }
  }

  const percent = Math.round((status?.progress ?? 0) * 100)
  const finished = status && !status.running && status.finishedAt

  return (
    <>
      <button
        type="button"
        onClick={() => void openDialog()}
        className="flex w-full items-center gap-1.5 rounded px-2 py-1 text-left text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
      >
        <RefreshCw size={14} aria-hidden />
        <span className="truncate">Rebuild search index</span>
      </button>
      <AlertDialog open={open} onOpenChange={setOpen}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Rebuild the search index</AlertDialogTitle>
            <AlertDialogDescription>
              The index that finds dates, amounts and statuses across all your databases is
              recomputed from your data. Nothing is lost, and you can keep working while it runs.
            </AlertDialogDescription>
          </AlertDialogHeader>
          {running && (
            <div className="space-y-1" role="status" aria-live="polite">
              <div
                className="h-2 w-full overflow-hidden rounded bg-muted"
                role="progressbar"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={percent}
                aria-label="Rebuild progress"
              >
                <div className="h-full bg-primary transition-all" style={{ width: `${percent}%` }} />
              </div>
              <p className="text-xs text-muted-foreground">Rebuilding… {percent}%</p>
            </div>
          )}
          {!running && finished && (
            <p role="status" className={`text-sm ${status.failed ? 'text-destructive' : 'text-muted-foreground'}`}>
              {status.failed
                ? 'The last rebuild failed. Check the server logs, then try again.'
                : `Last rebuilt ${new Date(status.finishedAt as string).toLocaleString('en')}.`}
            </p>
          )}
          {error && (
            <p role="alert" className="text-sm text-destructive">
              {error}
            </p>
          )}
          <AlertDialogFooter>
            <AlertDialogCancel>Close</AlertDialogCancel>
            <AlertDialogAction
              onClick={(e) => {
                // Keep the dialog open to show the progress.
                e.preventDefault()
                void start()
              }}
              disabled={running}
            >
              {running ? 'Rebuilding…' : 'Rebuild'}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}
