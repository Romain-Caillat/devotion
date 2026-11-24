import { useState } from 'react'
import type { TFunction } from 'i18next'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { grantPermission, type AgentAccess, type AgentChannel } from '@/lib/api'
import type { PermissionTuple, Relation } from '@/lib/types'
import { errorText } from '@/features/settings/errorText'
import { roleName, roleWithAbility } from '@/features/permissions/RoleBadge'
import { refreshAgentAccess } from './agentAccess'

/** Reading, or writing through the risk rule: an agent never manages. */
const AGENT_ROLES: Relation[] = ['viewer', 'editor']

export function agentName(channel: AgentChannel, t: TFunction<'agents'>): string {
  return channel === 'local' ? t('share.local') : t('share.mobile')
}

/**
 * An access row as the person reads it: "Claude" / "Claude mobile" for
 * their own agents, "Claude of alice@…" for someone else's (the server
 * labels an agent `<channel>:<owner email>`).
 */
export function accessRowName(
  row: PermissionTuple,
  access: AgentAccess | null,
  t: TFunction<'agents'>,
): string {
  if (row.subjectType !== 'agent') return row.subjectLabel
  const mine = access?.subjects.find((s) => s.id === row.subjectId)
  if (mine) return agentName(mine.channel, t)
  const sep = row.subjectLabel.indexOf(':')
  const channel = row.subjectLabel.slice(0, sep)
  if (sep < 0 || (channel !== 'local' && channel !== 'mobile')) return row.subjectLabel
  return t('share.someoneElse', {
    agent: agentName(channel, t),
    owner: row.subjectLabel.slice(sep + 1),
  })
}

/**
 * intelligence/share-with-agents — the share dialog's "Share with
 * Claude" section: one row per agent of the person, Reader or Editor.
 */
export function AgentShareSection({
  objectId,
  access,
  onShared,
}: {
  objectId: string
  access: AgentAccess | null
  onShared: () => void
}) {
  const { t } = useTranslation('agents')
  const { t: tp } = useTranslation('permissions')
  const [roles, setRoles] = useState<Record<AgentChannel, Relation>>({
    local: 'viewer',
    mobile: 'viewer',
  })
  const [busy, setBusy] = useState<AgentChannel | null>(null)
  if (!access) return null

  async function share(id: string, channel: AgentChannel) {
    setBusy(channel)
    try {
      await grantPermission({ objectId, relation: roles[channel], subjectType: 'agent', subjectId: id })
      toast.success(
        t('share.shared', {
          name: agentName(channel, t),
          role: roleName(roles[channel], tp),
        }),
      )
      onShared()
      void refreshAgentAccess()
    } catch (err) {
      toast.error(errorText(err, 'permissions', t('share.failed')))
    } finally {
      setBusy(null)
    }
  }

  return (
    <section className="border-t border-border pt-3" data-testid="share-agent-section">
      <h3 className="mb-1 text-sm font-semibold">{t('share.title')}</h3>
      <p className="mb-2 text-xs text-muted-foreground">{t('share.intro')}</p>
      <ul className="flex flex-col gap-2">
        {access.subjects.map(({ id, channel }) => {
          const name = agentName(channel, t)
          return (
            <li key={id} className="flex flex-col gap-2 sm:flex-row sm:items-center">
              <div className="flex min-w-0 flex-1 flex-col">
                <span className="text-sm font-medium">{name}</span>
                <span className="text-xs text-muted-foreground">
                  {channel === 'local' ? t('share.localHint') : t('share.mobileHint')}
                </span>
              </div>
              <Select
                value={roles[channel]}
                onValueChange={(v) => setRoles((r) => ({ ...r, [channel]: v as Relation }))}
              >
                <SelectTrigger
                  className="w-full sm:w-44"
                  aria-label={t('share.roleLabel', { name })}
                  data-testid={`share-agent-role-${channel}`}
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {AGENT_ROLES.map((r) => (
                    <SelectItem key={r} value={r}>
                      {roleWithAbility(r, tp)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
              <Button
                size="sm"
                disabled={busy !== null}
                aria-label={t('share.shareLabel', { name })}
                onClick={() => void share(id, channel)}
                data-testid={`share-agent-${channel}`}
              >
                {t('share.share')}
              </Button>
            </li>
          )
        })}
      </ul>
    </section>
  )
}
