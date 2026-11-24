import { Bot } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { sharedChannels, useAgentAccess } from './agentAccess'

/**
 * intelligence/share-with-agents — a small mark on a page or database
 * shared directly with Claude, so what an agent can reach shows at a
 * glance. What lies below is shared too, by inheritance, unmarked.
 */
export function AgentMark({ id }: { id: string }) {
  const { t } = useTranslation('agents')
  const channels = sharedChannels(useAgentAccess(), id)
  if (channels.length === 0) return null
  const label =
    channels.length === 2 ? t('mark.both') : channels[0] === 'local' ? t('mark.local') : t('mark.mobile')
  return (
    <span className="ml-1 inline-flex shrink-0 text-muted-foreground" title={label} aria-label={label} role="img">
      <Bot size={12} aria-hidden />
    </span>
  )
}
