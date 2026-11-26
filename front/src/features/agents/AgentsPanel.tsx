import { useEffect, useState } from 'react'
import { Copy } from 'lucide-react'
import { Trans, useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import {
  createAgentToken,
  listAgentTokens,
  revokeAgentToken,
  type AgentToken,
  type CreatedAgentToken,
} from '@/lib/api'
import { errorText } from '@/features/settings/errorText'
import { formatDate } from '@/lib/format'
import { publicOrigin } from '@/lib/serverOrigin'
import { AgentActivityDialog } from './AgentActivityDialog'
import { AgentSharedList } from './AgentSharedList'
import { useAgentAccess } from './agentAccess'

/** The MCP address agents connect to (same origin as the API). */
export function mcpServerUrl(): string {
  return `${publicOrigin()}/api/mcp`
}

/** The Claude Code command that registers this server with a token. */
export function claudeCodeCommand(token: string): string {
  return `claude mcp add --transport http devotion ${mcpServerUrl()} --header "Authorization: Bearer ${token}"`
}

/** The texts of one copyable field, each a whole sentence. */
interface CopyTexts {
  label: string
  button: string
  copied: string
  failed: string
}

function CopyField({ texts, value }: { texts: CopyTexts; value: string }) {
  return (
    <div className="flex items-center gap-2">
      <span className="w-28 shrink-0 text-xs text-muted-foreground">{texts.label}</span>
      <code className="min-w-0 flex-1 truncate rounded bg-muted px-2 py-1 text-xs">{value}</code>
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label={texts.button}
        onClick={() =>
          void navigator.clipboard
            ?.writeText(value)
            .then(() => toast.success(texts.copied))
            .catch(() => toast.error(texts.failed))
        }
      >
        <Copy size={14} aria-hidden />
      </Button>
    </div>
  )
}

/**
 * intelligence/open-to-external-agents — Settings section to let an
 * external agent (Claude Code, an MCP client) work in the space. Each
 * agent gets its own token, shown once and revocable here; it reads and
 * writes only what the person shared with Claude, and its writes are
 * tasks the person approves and can undo. Each token opens its Activity
 * panel (intelligence/show-agent-activity); `?agent=<token id>` in the
 * address opens it directly, as the "by Claude" mark does.
 */
export function AgentsPanel() {
  const { t } = useTranslation(['agents', 'common'])
  const [tokens, setTokens] = useState<AgentToken[] | null>(null)
  const [name, setName] = useState('')
  const [busy, setBusy] = useState(false)
  const [created, setCreated] = useState<CreatedAgentToken | null>(null)
  const access = useAgentAccess()
  const [watched, setWatched] = useState<string | null>(() => {
    try {
      return new URLSearchParams(window.location.search).get('agent')
    } catch {
      return null
    }
  })
  const field = (which: 'server' | 'token' | 'command'): CopyTexts => {
    switch (which) {
      case 'server':
        return {
          label: t('fields.server.label'),
          button: t('fields.server.copy'),
          copied: t('fields.server.copied'),
          failed: t('fields.server.copyFailed'),
        }
      case 'token':
        return {
          label: t('fields.token.label'),
          button: t('fields.token.copy'),
          copied: t('fields.token.copied'),
          failed: t('fields.token.copyFailed'),
        }
      case 'command':
        return {
          label: t('fields.command.label'),
          button: t('fields.command.copy'),
          copied: t('fields.command.copied'),
          failed: t('fields.command.copyFailed'),
        }
    }
  }

  useEffect(() => {
    let cancelled = false
    listAgentTokens()
      .then((list) => {
        if (!cancelled) setTokens(list)
      })
      .catch((error) => {
        if (!cancelled) toast.error(errorText(error, 'agents', t('panel.loadFailed')))
      })
    return () => {
      cancelled = true
    }
  }, [t])

  async function handleCreate(event: React.FormEvent) {
    event.preventDefault()
    const trimmed = name.trim()
    if (!trimmed) return
    setBusy(true)
    try {
      const minted = await createAgentToken(trimmed)
      setCreated(minted)
      setTokens((prev) => [minted, ...(prev ?? [])])
      setName('')
    } catch (error) {
      toast.error(errorText(error, 'agents', t('panel.createFailed')))
    } finally {
      setBusy(false)
    }
  }

  async function handleRevoke(id: string) {
    try {
      await revokeAgentToken(id)
      setTokens((prev) => (prev ?? []).filter((p) => p.id !== id))
      if (created?.id === id) setCreated(null)
    } catch (error) {
      toast.error(errorText(error, 'agents', t('panel.revokeFailed')))
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <p className="text-sm text-muted-foreground">{t('panel.intro')}</p>
      <p className="text-xs text-muted-foreground">{t('panel.safety')}</p>

      <p className="text-xs text-muted-foreground">{t('panel.connector')}</p>
      <CopyField texts={field('server')} value={mcpServerUrl()} />

      {created && (
        <div
          role="status"
          className="flex flex-col gap-2 rounded-md border border-amber-500/40 bg-amber-500/10 p-3"
        >
          <p className="text-xs">
            <Trans
              t={t}
              i18nKey="created.intro"
              values={{ name: created.name, date: formatDate(created.expiresAt) }}
              components={{ strong: <strong /> }}
            />
          </p>
          <CopyField texts={field('token')} value={created.token} />
          <CopyField texts={field('command')} value={claudeCodeCommand(created.token)} />
        </div>
      )}

      <form onSubmit={(e) => void handleCreate(e)} className="flex gap-2">
        <Input
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder={t('form.namePlaceholder')}
          aria-label={t('form.nameLabel')}
          maxLength={100}
        />
        <Button type="submit" disabled={busy || !name.trim()}>
          {busy ? t('form.creating') : t('form.create')}
        </Button>
      </form>

      <div className="flex flex-col gap-1">
        {tokens === null ? (
          <p className="text-xs text-muted-foreground">{t('common:status.loading')}</p>
        ) : tokens.length === 0 ? (
          <p className="text-xs text-muted-foreground">{t('list.empty')}</p>
        ) : (
          <ul className="flex flex-col gap-1">
            {tokens.map((p) => (
              <li key={p.id} className="flex items-center gap-2 text-xs">
                <span className="min-w-0 flex-1 truncate font-medium">{p.name}</span>
                <span className="text-muted-foreground">
                  {p.connector
                    ? t('list.connector', {
                        date: formatDate(p.lastUsedAt ?? p.createdAt),
                        expires: formatDate(p.expiresAt),
                      })
                    : p.lastUsedAt
                    ? t('list.used', { date: formatDate(p.lastUsedAt), expires: formatDate(p.expiresAt) })
                    : t('list.unused', { expires: formatDate(p.expiresAt) })}
                </span>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  aria-label={t('activity.openLabel', { name: p.name })}
                  onClick={() => setWatched(p.id)}
                >
                  {t('activity.open')}
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  aria-label={t('list.revokeLabel', { name: p.name })}
                  onClick={() => void handleRevoke(p.id)}
                >
                  {t('common:actions.revoke')}
                </Button>
              </li>
            ))}
          </ul>
        )}
      </div>
      <AgentSharedList access={access} />
      {watched && (
        <AgentActivityDialog
          tokenId={watched}
          open
          onOpenChange={(o) => {
            if (!o) setWatched(null)
          }}
          onRevoke={() => {
            const id = watched
            setWatched(null)
            void handleRevoke(id)
          }}
        />
      )}
    </div>
  )
}
