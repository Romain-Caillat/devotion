import { useEffect, useState } from 'react'
import { Bot } from 'lucide-react'
import { useInRouterContext, useNavigate } from 'react-router'
import { useTranslation } from 'react-i18next'
import { getAgentTouch, type AgentTouch } from '@/lib/api'
import { formatRelativeTime } from '@/lib/format'

/**
 * intelligence/show-agent-activity — "Created by Claude Code" on a page
 * or database an agent of the person made or last changed (and that
 * change still stands). It opens that agent's Activity panel. Outside a
 * router (a preview, a test) it shows nothing.
 */
export function AgentTouchMark({ blockId, className = '' }: { blockId: string; className?: string }) {
  return useInRouterContext() ? <Mark blockId={blockId} className={className} /> : null
}

function Mark({ blockId, className }: { blockId: string; className: string }) {
  const { t } = useTranslation('agents')
  const navigate = useNavigate()
  const [touch, setTouch] = useState<AgentTouch | null>(null)

  useEffect(() => {
    let cancelled = false
    setTouch(null)
    Promise.resolve()
      .then(() => getAgentTouch(blockId))
      .then((found) => {
        if (!cancelled) setTouch(found ?? null)
      })
      // Offline, or nothing to say: no mark.
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [blockId])

  // A mark must never take the page down: no date, no mark.
  if (!touch || !Number.isFinite(Date.parse(touch.at))) return null
  const what = t(`touch.${touch.kind}`, { agent: touch.agent || 'Claude' })
  const when = formatRelativeTime(touch.at)
  return (
    <button
      type="button"
      onClick={() => void navigate(`/settings?agent=${touch.tokenId}#agents`)}
      title={t('touch.label', { what, when })}
      aria-label={t('touch.label', { what, when })}
      className={`inline-flex shrink-0 items-center gap-1 rounded-full border border-border px-2 py-0.5 text-xs text-muted-foreground hover:text-foreground ${className}`}
    >
      <Bot size={12} aria-hidden />
      {what}
    </button>
  )
}
