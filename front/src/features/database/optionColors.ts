import type { OptionColor } from '@/lib/types'

/**
 * Story 2.5 — single source of truth for Tailwind classes applied to
 * Select option chips (cells, Kanban column headers, active filter
 * chips). Each colour pairs a light and dark variant so contrast is
 * WCAG AA in both themes.
 *
 * Do NOT inline these classes per component — drift across surfaces
 * produces "orange in cells, amber in Kanban" UX bugs.
 */
export const OPTION_COLOR_CLASSES: Record<OptionColor, string> = {
  gray: 'bg-gray-100 text-gray-900 dark:bg-gray-800 dark:text-gray-100',
  red: 'bg-red-100 text-red-900 dark:bg-red-950 dark:text-red-100',
  orange: 'bg-orange-100 text-orange-900 dark:bg-orange-950 dark:text-orange-100',
  yellow: 'bg-yellow-100 text-yellow-900 dark:bg-yellow-950 dark:text-yellow-100',
  green: 'bg-green-100 text-green-900 dark:bg-green-950 dark:text-green-100',
  blue: 'bg-blue-100 text-blue-900 dark:bg-blue-950 dark:text-blue-100',
  purple: 'bg-purple-100 text-purple-900 dark:bg-purple-950 dark:text-purple-100',
  pink: 'bg-pink-100 text-pink-900 dark:bg-pink-950 dark:text-pink-100',
}

/**
 * Neutral chip classes for orphan values (a stored Select cell that no
 * longer matches any declared option — see AC12).
 */
export const ORPHAN_CHIP_CLASSES =
  'bg-muted text-muted-foreground italic'
