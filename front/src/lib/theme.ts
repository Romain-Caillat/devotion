/**
 * Light / dark appearance, remembered on this device. "system" follows
 * the OS setting live; the choice is applied by toggling the `dark`
 * class on <html>, which the Tailwind theme reads.
 */
export type ThemeChoice = 'system' | 'light' | 'dark'

export const THEME_CHOICES: readonly ThemeChoice[] = ['system', 'light', 'dark']
const STORAGE_KEY = 'devotion.theme'
/** Sent on `window` when the choice changes. */
export const THEME_EVENT = 'devotion:theme'
const media = () => window.matchMedia('(prefers-color-scheme: dark)')

export function getThemeChoice(): ThemeChoice {
  try {
    const v = localStorage.getItem(STORAGE_KEY)
    if (v === 'light' || v === 'dark' || v === 'system') return v
  } catch {
    // Storage blocked (private window): fall back to the OS setting.
  }
  return 'system'
}

export function applyTheme(choice: ThemeChoice = getThemeChoice()) {
  const dark = choice === 'dark' || (choice === 'system' && media().matches)
  document.documentElement.classList.toggle('dark', dark)
}

export function setThemeChoice(choice: ThemeChoice) {
  try {
    localStorage.setItem(STORAGE_KEY, choice)
  } catch {
    // Not remembered, but still applied for this visit.
  }
  applyTheme(choice)
  window.dispatchEvent(new Event(THEME_EVENT))
}

/** Applies the saved choice now and keeps "system" in step with the OS. */
export function initTheme() {
  applyTheme()
  media().addEventListener('change', () => {
    if (getThemeChoice() === 'system') applyTheme('system')
  })
}
