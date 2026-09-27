import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Button } from '@/components/ui/button'
import {
  getSemanticIndexStatus,
  rebuildSemanticIndex,
  type SemanticIndexStatus,
} from '@/lib/api'
import { apiErrorMessage } from '@/lib/errorMessages'
import { formatDateTime } from '@/lib/format'

const POLL_MS = 1000

/**
 * global-query/rebuild-index — Settings section that rebuilds the index
 * used to search across every database, with its progress. The index
 * is derived from the data, so a rebuild never loses anything and the
 * app stays usable while it runs.
 */
export function RebuildIndexPanel() {
  const { t } = useTranslation('semanticIndex')
  const [status, setStatus] = useState<SemanticIndexStatus | null>(null)
  const [error, setError] = useState<string | null>(null)

  const running = status?.running ?? false

  useEffect(() => {
    let cancelled = false
    getSemanticIndexStatus()
      .then((s) => !cancelled && setStatus(s))
      .catch((e) => !cancelled && setError(apiErrorMessage(e, 'semanticIndex') ?? t('panel.statusFailed')))
    return () => {
      cancelled = true
    }
  }, [t])

  // Follow a running rebuild while mounted: one read per tick, the
  // next tick scheduled by the status it returns.
  useEffect(() => {
    if (!running) return
    let cancelled = false
    const timer = setTimeout(() => {
      getSemanticIndexStatus()
        .then((s) => !cancelled && setStatus(s))
        .catch((e) => !cancelled && setError(apiErrorMessage(e, 'semanticIndex') ?? t('panel.progressFailed')))
    }, POLL_MS)
    return () => {
      cancelled = true
      clearTimeout(timer)
    }
  }, [running, status, t])

  async function start() {
    setError(null)
    try {
      setStatus(await rebuildSemanticIndex())
    } catch (e) {
      setError(apiErrorMessage(e, 'semanticIndex') ?? t('panel.startFailed'))
    }
  }

  const percent = Math.round((status?.progress ?? 0) * 100)
  const finished = status && !status.running && status.finishedAt

  return (
    <div className="space-y-3">
      <p className="text-sm text-muted-foreground">
        {t('panel.intro')}
      </p>
      {running && (
        <div className="space-y-1" role="status" aria-live="polite">
          <div
            className="h-2 w-full overflow-hidden rounded bg-muted"
            role="progressbar"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={percent}
            aria-label={t('panel.progressLabel')}
          >
            <div className="h-full bg-primary transition-all" style={{ width: `${percent}%` }} />
          </div>
          <p className="text-xs text-muted-foreground">{t('panel.progress', { percent })}</p>
        </div>
      )}
      {!running && finished && (
        <p role="status" className={`text-sm ${status.failed ? 'text-destructive' : 'text-muted-foreground'}`}>
          {status.failed
            ? t('panel.failed')
            : t('panel.lastRebuilt', { when: formatDateTime(status.finishedAt as string) })}
        </p>
      )}
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      <Button size="sm" onClick={() => void start()} disabled={running}>
        {running ? t('panel.rebuilding') : t('panel.rebuild')}
      </Button>
    </div>
  )
}
