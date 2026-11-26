import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import type { AgentAccess, AgentChannel } from '@/lib/api'
import { roleName } from '@/features/permissions/RoleBadge'
import { agentName } from './AgentShareSection'

/** Where a shared block opens. */
function sharedPath(blockType: string, id: string): string {
  return blockType === 'collection' ? `/database/${id}` : `/page/${id}`
}

/**
 * intelligence/share-with-agents — Settings › Agents: what each of the
 * person's two Claudes can see, at a glance. Nothing is shared by
 * default, so a freshly connected Claude finds nothing; the empty state
 * says so and says where to share, instead of leaving the first
 * conversation to fail without a word.
 */
export function AgentSharedList({ access }: { access: AgentAccess | null }) {
  const { t } = useTranslation('agents')
  const { t: tp } = useTranslation('permissions')
  if (!access) return null
  const channels: AgentChannel[] = ['local', 'mobile']
  return (
    <section className="flex flex-col gap-3" data-testid="agent-shared-list">
      <h3 className="text-sm font-semibold">{t('sees.title')}</h3>
      {channels.map((channel) => {
        const name = agentName(channel, t)
        const rows = access.shared.filter((s) => s.channel === channel)
        return (
          <div key={channel} className="flex flex-col gap-1">
            <p className="text-xs font-medium">{name}</p>
            {rows.length === 0 ? (
              <p
                className="rounded-md border border-dashed border-border p-2 text-xs text-muted-foreground"
                data-testid={`agent-shared-empty-${channel}`}
              >
                {t('sees.empty', { name })}
              </p>
            ) : (
              <ul className="flex flex-col gap-0.5">
                {rows.map((row) => (
                  <li key={row.blockId} className="flex items-center gap-2 text-xs">
                    <Link
                      to={sharedPath(row.blockType, row.blockId)}
                      className="min-w-0 flex-1 truncate hover:underline"
                    >
                      {row.title || t('activity.untitled')}
                    </Link>
                    <span className="shrink-0 text-muted-foreground">
                      {roleName(row.relation, tp)}
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </div>
        )
      })}
    </section>
  )
}
