import { i18n } from '@/i18n'
import { cryptoErrorMessage } from '@/lib/crypto/errors'
import type { Level } from '@/lib/crypto/keys'
import { formatDate, formatNumber } from '@/lib/format'
import { passkeyErrorMessage } from '@/lib/passkeyErrors'

/** "Secret" / "YubiKey" in the language on screen. */
export function levelLabel(level: Level): string {
  return i18n.t(`protection:level.${level}`)
}

/** Text for a failed unlock, seal or open: a crypto code, a cancelled
 *  passkey prompt, a server code, else `fallback`. */
export function protectionErrorText(err: unknown, fallback: string): string {
  return cryptoErrorMessage(err) ?? passkeyErrorMessage(err, fallback)
}

/** The column types whose cells can hold a protected value (the server
 *  refuses the others). */
export type ProtectableType = 'text' | 'number' | 'date'

export function isProtectableType(type: string): type is ProtectableType {
  return type === 'text' || type === 'number' || type === 'date'
}

/** A clear cell value (or a hint) as shown on screen. */
export function formatClear(type: ProtectableType, value: unknown): string {
  if (value == null || value === '') return ''
  if (type === 'number' && typeof value === 'number') return formatNumber(value)
  if (type === 'date' && typeof value === 'string') {
    const ts = Date.parse(value)
    if (!Number.isNaN(ts)) return formatDate(ts, { dateStyle: 'medium', timeZone: 'UTC' })
  }
  return String(value)
}

/** A clear cell value as copied: the text, the number, the day. */
export function copyText(type: ProtectableType, value: unknown): string {
  if (type === 'date' && typeof value === 'string') return value.slice(0, 10)
  return value == null ? '' : String(value)
}

/** Parse what a person typed into the column's canonical value (`null`
 *  when empty or not a value of that type). */
export function parseTyped(type: ProtectableType, raw: string): string | number | null {
  const s = raw.trim()
  if (!s) return null
  if (type === 'number') {
    const n = Number(s.replace(',', '.'))
    return Number.isFinite(n) ? n : null
  }
  if (type === 'date') return /^\d{4}-\d{2}-\d{2}$/.test(s) ? `${s}T00:00:00Z` : null
  return s
}

/** A canonical value back into what the input shows. */
export function toInput(type: ProtectableType, value: unknown): string {
  if (value == null) return ''
  if (type === 'date' && typeof value === 'string') return value.slice(0, 10)
  return String(value)
}
