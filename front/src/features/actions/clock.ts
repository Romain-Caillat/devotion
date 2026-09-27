import type { ActionRunClock } from '@/lib/api'
import { formatDate, formatDateTime } from '@/lib/format'

const pad = (n: number) => String(n).padStart(2, '0')

/**
 * When a run happens, as this device sees it: the server has no idea of
 * the clicker's timezone (just after midnight in Paris is still
 * yesterday in UTC) nor of their language, so the day, the time with
 * its offset and both written forms travel with the run.
 */
export function runClock(at: Date = new Date()): ActionRunClock {
  const today = `${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}`
  const offset = -at.getTimezoneOffset()
  const sign = offset >= 0 ? '+' : '-'
  const abs = Math.abs(offset)
  const time = `${pad(at.getHours())}:${pad(at.getMinutes())}:${pad(at.getSeconds())}`
  return {
    today,
    now: `${today}T${time}${sign}${pad(Math.floor(abs / 60))}:${pad(abs % 60)}`,
    todayText: formatDate(at, { dateStyle: 'long' }),
    nowText: formatDateTime(at, { dateStyle: 'long', timeStyle: 'short' }),
  }
}
