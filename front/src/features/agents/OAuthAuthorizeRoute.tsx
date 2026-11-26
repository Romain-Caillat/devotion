import { useEffect, useState } from 'react'
import { Trans, useTranslation } from 'react-i18next'
import { useSearchParams } from 'react-router'
import { Button } from '@/components/ui/button'
import { approveOAuth, getOAuthClient } from '@/lib/api'
import { useAgentAccess } from './agentAccess'

/** The client's redirect address with an OAuth error, `state` kept. */
export function deniedUrl(redirectUri: string, state: string | null): string {
  const url = new URL(redirectUri)
  url.searchParams.set('error', 'access_denied')
  if (state) url.searchParams.set('state', state)
  return url.toString()
}

/**
 * intelligence/connect-claude-everywhere — `/oauth/authorize`, the
 * authorization endpoint of Devotion's OAuth server. An MCP client (a
 * claude.ai connector) sends the person here once; signed in with their
 * passkey, they allow it, and it can then read and write in their space
 * with their rights from every device they use Claude on. Nothing is
 * shown, nor sent back, unless the redirect address is one the client
 * registered.
 */
export function OAuthAuthorizeRoute() {
  const { t } = useTranslation(['agents', 'common'])
  const [params] = useSearchParams()
  const clientId = params.get('client_id') ?? ''
  const redirectUri = params.get('redirect_uri') ?? ''
  const state = params.get('state')
  const [client, setClient] = useState<{ name: string } | null>(null)
  const [failed, setFailed] = useState(false)
  const [busy, setBusy] = useState(false)
  // intelligence/share-with-agents — a connector is "Claude mobile",
  // which sees nothing until something is shared with it: say so before
  // the person allows, not after a first conversation that finds nothing.
  const access = useAgentAccess()
  const mobileShares = access?.shared.filter((s) => s.channel === 'mobile').length ?? null

  const validRequest =
    params.get('response_type') === 'code' && clientId !== '' && redirectUri !== ''

  useEffect(() => {
    if (!validRequest) {
      setFailed(true)
      return
    }
    let cancelled = false
    getOAuthClient(clientId, redirectUri)
      .then((c) => {
        if (!cancelled) setClient(c)
      })
      .catch(() => {
        if (!cancelled) setFailed(true)
      })
    return () => {
      cancelled = true
    }
  }, [clientId, redirectUri, validRequest])

  async function allow() {
    setBusy(true)
    try {
      const { redirectTo } = await approveOAuth({
        clientId,
        redirectUri,
        codeChallenge: params.get('code_challenge') ?? '',
        codeChallengeMethod: params.get('code_challenge_method') ?? undefined,
        state: state ?? undefined,
        resource: params.get('resource') ?? undefined,
      })
      window.location.assign(redirectTo)
    } catch {
      setFailed(true)
      setBusy(false)
    }
  }

  return (
    <div className="flex flex-1 items-center justify-center p-4">
      <div className="flex w-full max-w-md flex-col gap-4 rounded-lg border p-6">
        <h1 className="text-lg font-semibold">{t('consent.title')}</h1>
        {failed ? (
          <p className="text-sm text-muted-foreground">{t('consent.invalid')}</p>
        ) : client === null ? (
          <p className="text-sm text-muted-foreground">{t('common:status.loading')}</p>
        ) : (
          <>
            <p className="text-sm">
              <Trans
                t={t}
                i18nKey="consent.ask"
                values={{ name: client.name }}
                components={{ strong: <strong /> }}
              />
            </p>
            {mobileShares !== null && (
              <p
                className={
                  mobileShares === 0
                    ? 'rounded-md border border-amber-500/40 bg-amber-500/10 p-2 text-xs'
                    : 'text-xs text-muted-foreground'
                }
                data-testid="consent-shares"
              >
                {mobileShares === 0
                  ? t('consent.nothingShared')
                  : t('consent.shared', { count: mobileShares })}
              </p>
            )}
            <p className="text-xs text-muted-foreground">{t('panel.safety')}</p>
            <p className="text-xs text-muted-foreground">{t('consent.revoke')}</p>
            <div className="flex justify-end gap-2">
              <Button
                type="button"
                variant="ghost"
                disabled={busy}
                onClick={() => window.location.assign(deniedUrl(redirectUri, state))}
              >
                {t('consent.deny')}
              </Button>
              <Button type="button" disabled={busy} onClick={() => void allow()}>
                {t('consent.allow')}
              </Button>
            </div>
          </>
        )}
      </div>
    </div>
  )
}
