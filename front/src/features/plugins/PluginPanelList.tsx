import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { apiErrorMessage } from '@/lib/errorMessages'
import { listPlugins, pluginText, type Plugin } from '@/lib/plugins'

/** The panels of every approved plugin, for the widget picker. */
export function PluginPanelList({
  onPick,
  disabled,
}: {
  onPick: (plugin: string, panel: string) => void
  disabled: boolean
}) {
  const { t, i18n } = useTranslation('plugins')
  const [plugins, setPlugins] = useState<Plugin[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  useEffect(() => {
    let gone = false
    listPlugins()
      .then((all) => !gone && setPlugins(all.filter((p) => p.manifest)))
      .catch((e) => !gone && setError(apiErrorMessage(e, 'plugins') ?? t('loadFailed')))
    return () => {
      gone = true
    }
  }, [t])
  if (error || !plugins || plugins.length === 0) {
    return (
      <p role={error ? 'alert' : undefined} className="px-1 text-sm text-muted-foreground">
        {error ?? (plugins ? t('picker.none') : t('picker.loading'))}
      </p>
    )
  }
  return (
    <ul role="menu" aria-label={t('listLabel')} className="flex flex-col gap-1">
      {plugins.flatMap(({ id, manifest }) =>
        (manifest?.panels ?? []).map((panel) => (
          <li key={`${id}:${panel.id}`} role="none">
            <button
              type="button"
              role="menuitem"
              onClick={() => onPick(id, panel.id)}
              disabled={disabled}
              className="w-full rounded px-2 py-1.5 text-left text-sm hover:bg-muted focus:outline-none focus:ring-1 focus:ring-ring disabled:opacity-50"
            >
              <div className="font-medium">{pluginText(panel.title, i18n.language)}</div>
              <div className="text-xs text-muted-foreground">
                {manifest && pluginText(manifest.name, i18n.language)}
              </div>
            </button>
          </li>
        )),
      )}
    </ul>
  )
}
