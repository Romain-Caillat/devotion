import { useCallback, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router'
import { toast } from 'sonner'
import { apiErrorMessage } from '@/lib/errorMessages'
import { needsApproval, parsePluginConfig, pluginText, runPluginAction, usePluginState } from '@/lib/plugins'
import type { WidgetLayoutEntry } from '@/lib/types'
import { PluginParts, type RunAction } from './PluginParts'

/**
 * plugins/register-widget-types — one panel of a plugin, followed live.
 * A wall or a guest never asks: the server only answers an administrator.
 */
export function PluginWidgetBody({ entry, unavailable = false }: { entry: WidgetLayoutEntry; unavailable?: boolean }) {
  const { t } = useTranslation('plugins')
  const config = parsePluginConfig(entry.config)
  if (unavailable) return <Note>{t('widget.unavailable')}</Note>
  if (!config) return <Note>{t('widget.unknown')}</Note>
  return <Panel key={config.plugin} plugin={config.plugin} panel={config.panel} />
}

function Note({ children, alert = false }: { children: React.ReactNode; alert?: boolean }) {
  return (
    <p role={alert ? 'alert' : undefined} className="text-sm text-muted-foreground">
      {children}
    </p>
  )
}

function Panel({ plugin, panel }: { plugin: string; panel: string }) {
  const { t, i18n } = useTranslation('plugins')
  const state = usePluginState(plugin)
  const [refused, setRefused] = useState(0)
  const run = useCallback<RunAction>(
    async (action, key, value) => {
      let why: string | null = null
      try {
        const said = await runPluginAction(plugin, { action, key, value })
        if (said !== null) why = pluginText(said, i18n.language)
      } catch (e) {
        why = apiErrorMessage(e, 'plugins') ?? t('widget.actionFailed')
      }
      if (why === null) return
      toast.error(why)
      // Nothing changed at the plugin, so nothing will arrive: draw the
      // controls again from what it last said.
      setRefused((n) => n + 1)
    },
    [plugin, i18n.language, t],
  )
  if (state.status === 'loading') return <Note>{t('widget.loading')}</Note>
  if (state.status === 'failed') {
    return (
      <Note alert>
        {apiErrorMessage(state.error, 'plugins') ?? t('widget.failed')}
        {needsApproval(state.error) && (
          <>
            {' '}
            <Link to="/settings#plugins" className="underline">
              {t('widget.review')}
            </Link>
          </>
        )}
      </Note>
    )
  }
  const parts = state.panels[panel]
  if (!parts) return <Note>{t('widget.unknown')}</Note>
  return (
    <div className="flex h-full flex-col gap-3 overflow-y-auto pr-1">
      <PluginParts key={refused} parts={parts} run={run} />
    </div>
  )
}
