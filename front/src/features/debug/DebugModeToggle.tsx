import { useId } from 'react'
import { useTranslation } from 'react-i18next'
import { setDebugMode, useDebugMode } from '@/lib/debugMode'

/** Settings → Developer: show the sidebar's Debug button on this device. */
export function DebugModeToggle() {
  const { t } = useTranslation('debug')
  const id = useId()
  const on = useDebugMode()
  return (
    <div className="flex flex-col gap-1 text-sm">
      <div className="flex items-center gap-2">
        <input
          id={id}
          type="checkbox"
          checked={on}
          onChange={(e) => setDebugMode(e.target.checked)}
          className="size-4 accent-primary"
        />
        <label htmlFor={id}>{t('settings.label')}</label>
      </div>
      <p className="text-xs text-muted-foreground">{t('settings.hint')}</p>
    </div>
  )
}
