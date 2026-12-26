import { useEffect, useId, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { THEME_CHOICES, THEME_EVENT, getThemeChoice, setThemeChoice, type ThemeChoice } from '@/lib/theme'
import { cn } from '@/lib/utils'

/** Light, dark or follow the system — remembered on this device. */
export function ThemePicker({ className }: { className?: string }) {
  const { t } = useTranslation('settings')
  const id = useId()
  const [value, setValue] = useState<ThemeChoice>(getThemeChoice)
  // The command palette switches it too.
  useEffect(() => {
    const follow = () => setValue(getThemeChoice())
    window.addEventListener(THEME_EVENT, follow)
    return () => window.removeEventListener(THEME_EVENT, follow)
  }, [])

  return (
    <div className={cn('flex flex-col gap-1 text-sm', className)}>
      <div className="flex items-center gap-2">
        <label htmlFor={id} className="text-muted-foreground">
          {t('theme.label')}
        </label>
        <select
          id={id}
          value={value}
          onChange={(e) => {
            const next = e.target.value as ThemeChoice
            setValue(next)
            setThemeChoice(next)
          }}
          className="rounded border border-input bg-background px-2 py-1 focus:outline-none focus:ring-1 focus:ring-ring"
        >
          {THEME_CHOICES.map((choice) => (
            <option key={choice} value={choice}>
              {t(`theme.${choice}`)}
            </option>
          ))}
        </select>
      </div>
      <p className="text-xs text-muted-foreground">{t('theme.hint')}</p>
    </div>
  )
}
