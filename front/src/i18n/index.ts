import i18n, { type BackendModule, type ResourceKey } from 'i18next'
import { initReactI18next } from 'react-i18next'
import { formatNumber } from '@/lib/format'
import {
  DEFAULT_LANGUAGE,
  LANGUAGES,
  NAMESPACES,
  detectLanguage,
  storeLanguage,
  type Language,
} from './config'

/**
 * platform/translate-the-interface — the one i18next instance.
 *
 * - Each language is a lazily loaded chunk (`locales/<lang>/index.ts`);
 *   French users download French only; English users also download
 *   French, the fallback (i18next loads it up front, not on a miss).
 * - Plurals are i18next's own `_one` / `_many` / `_other` suffixes,
 *   resolved by `Intl.PluralRules`: no ICU runtime.
 * - `main.tsx` awaits `initI18n()` before the first render, so there
 *   is no Suspense boundary and no flash of the wrong language.
 * - Plain functions (lib/ helpers) call `i18n.t('ns:key')`; components
 *   use `useTranslation('ns')`.
 */

const loaders: Record<Language, () => Promise<{ default: Record<string, ResourceKey> }>> = {
  fr: () => import('./locales/fr/index.ts'),
  en: () => import('./locales/en/index.ts'),
}

const lazyLocales: BackendModule = {
  type: 'backend',
  init() {},
  read(language, namespace, callback) {
    const load = loaders[language as Language]
    if (!load) {
      callback(null, {})
      return
    }
    load().then(
      (mod) => callback(null, mod.default[namespace] ?? {}),
      (err: unknown) => callback(err instanceof Error ? err : new Error(String(err)), false),
    )
  },
}

i18n.on('languageChanged', (lng) => {
  if (typeof document !== 'undefined') document.documentElement.lang = lng
})

let ready: Promise<unknown> | null = null

/**
 * Starts i18next in `language` (detected by default) and resolves once
 * that language's texts are loaded. Idempotent: later calls return
 * the first start.
 */
export function initI18n(language: Language = detectLanguage()): Promise<unknown> {
  ready ??= i18n
    .use(lazyLocales)
    .use(initReactI18next)
    .init({
      lng: language,
      fallbackLng: DEFAULT_LANGUAGE,
      supportedLngs: [...LANGUAGES],
      load: 'languageOnly',
      ns: [...NAMESPACES],
      defaultNS: 'common',
      interpolation: { escapeValue: false }, // React escapes already.
      react: { useSuspense: false },
    })
    .then((t) => {
      // `{{count, number}}` in a text: "1 000 000" / "1,000,000", through
      // the one number formatter. A value that is not a number (already
      // written out) passes as is.
      i18n.services.formatter?.add('number', (value: unknown) =>
        typeof value === 'number' ? formatNumber(value) : String(value),
      )
      return t
    })
  return ready
}

/** Shows the interface in `language` and remembers it on this device. */
export async function setLanguage(language: Language): Promise<void> {
  storeLanguage(language)
  await i18n.changeLanguage(language)
}

/** The language on screen, narrowed to one Devotion speaks. */
export function currentLanguage(): Language {
  const lng = i18n.resolvedLanguage ?? i18n.language ?? ''
  return (LANGUAGES as readonly string[]).includes(lng) ? (lng as Language) : DEFAULT_LANGUAGE
}

export { i18n }
