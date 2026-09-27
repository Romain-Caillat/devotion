import { useId } from 'react'
import { useTranslation } from 'react-i18next'
import { setLanguage } from '@/i18n'
import { LANGUAGES, LANGUAGE_NAMES, type Language } from '@/i18n/config'
import { cn } from '@/lib/utils'

/**
 * platform/translate-the-interface — the interface language, remembered
 * on this device. Shown on the sign-in screens and in Settings. Each
 * language is named in itself, so anyone can find theirs.
 */
export function LanguagePicker({ className, showHint = false }: { className?: string; showHint?: boolean }) {
  const { t, i18n } = useTranslation('common')
  const id = useId()
  const value = (LANGUAGES as readonly string[]).includes(i18n.resolvedLanguage ?? '')
    ? (i18n.resolvedLanguage as Language)
    : LANGUAGES[0]

  return (
    <div className={cn('flex flex-col gap-1 text-sm', className)}>
      <div className="flex items-center gap-2">
        <label htmlFor={id} className="text-muted-foreground">
          {t('language.label')}
        </label>
        <select
          id={id}
          value={value}
          onChange={(e) => void setLanguage(e.target.value as Language)}
          className="rounded border border-input bg-background px-2 py-1 focus:outline-none focus:ring-1 focus:ring-ring"
        >
          {LANGUAGES.map((lang) => (
            <option key={lang} value={lang} lang={lang}>
              {LANGUAGE_NAMES[lang]}
            </option>
          ))}
        </select>
      </div>
      {showHint && <p className="text-xs text-muted-foreground">{t('language.hint')}</p>}
    </div>
  )
}
