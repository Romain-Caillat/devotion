/**
 * platform/translate-the-interface — languages, namespaces and the
 * language detection rule. Pure data and pure functions: no i18next
 * import here, so the rule is testable on its own.
 */

/** Interface languages, in the order the picker lists them. */
export const LANGUAGES = ['fr', 'en'] as const
export type Language = (typeof LANGUAGES)[number]

/** The household's language: used when nothing else decides. */
export const DEFAULT_LANGUAGE: Language = 'fr'

/** Each language's name, written in that language (never translated). */
export const LANGUAGE_NAMES: Record<Language, string> = {
  fr: 'Français',
  en: 'English',
}

/**
 * BCP 47 tag handed to `Intl` for each interface language. English is
 * British English: day-first dates and a 24-hour clock, like the
 * French interface, for a household living in France.
 */
export const INTL_LOCALES: Record<Language, string> = {
  fr: 'fr-FR',
  en: 'en-GB',
}

/**
 * One namespace per zone of the interface. Each namespace is a pair of
 * files, `locales/fr/<ns>.json` and `locales/en/<ns>.json`, owned by
 * exactly one zone (see the ticket `platform/translate-the-interface`).
 * `common` holds the words every screen shares; `errors` the messages
 * for server error codes and the lib/ helpers.
 */
export const NAMESPACES = [
  'common',
  'errors',
  'auth',
  'shell',
  'sidebar',
  'search',
  'trash',
  'guest',
  'database',
  'databaseLayouts',
  'globalCalendar',
  'globalViews',
  'editor',
  'dashboard',
  'settings',
  'devices',
  'backups',
  'import',
  'export',
  'semanticIndex',
  'audit',
  'permissions',
  'calendarApps',
  'household',
  'linkedViews',
  'debug',
  'protection',
  'assistant',
  'questions',
  'documents',
  'mail',
  'tasks',
  'agents',
  'plugins',
] as const
export type Namespace = (typeof NAMESPACES)[number]

/** Where this device remembers the chosen language. */
export const LANGUAGE_STORAGE_KEY = 'devotion.language'

function asLanguage(tag: string | null | undefined): Language | null {
  if (!tag) return null
  const base = tag.toLowerCase().split(/[-_]/)[0]
  return (LANGUAGES as readonly string[]).includes(base) ? (base as Language) : null
}

/**
 * The language to show: the choice made on this device, else the first
 * browser (or OS, inside the Tauri shell) language Devotion speaks,
 * else French.
 */
export function detectLanguage(
  stored: string | null = readStoredLanguage(),
  browser: readonly string[] = browserLanguages(),
): Language {
  const chosen = asLanguage(stored)
  if (chosen) return chosen
  for (const tag of browser) {
    const lang = asLanguage(tag)
    if (lang) return lang
  }
  return DEFAULT_LANGUAGE
}

export function readStoredLanguage(): string | null {
  try {
    return localStorage.getItem(LANGUAGE_STORAGE_KEY)
  } catch {
    return null
  }
}

export function storeLanguage(lang: Language): void {
  try {
    localStorage.setItem(LANGUAGE_STORAGE_KEY, lang)
  } catch {
    // Storage blocked (private window): the choice lasts this visit.
  }
}

function browserLanguages(): readonly string[] {
  if (typeof navigator === 'undefined') return []
  if (navigator.languages?.length) return navigator.languages
  return navigator.language ? [navigator.language] : []
}
