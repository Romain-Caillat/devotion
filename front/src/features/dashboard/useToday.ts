import { useEffect, useState } from 'react'
import { localDayKey } from './entryValues'

/** Today as `yyyy-MM-dd`; a screen left on moves to the next day. */
export function useToday(): string {
  const [today, setToday] = useState(() => localDayKey(new Date()))
  useEffect(() => {
    const timer = window.setInterval(() => setToday(localDayKey(new Date())), 60_000)
    return () => window.clearInterval(timer)
  }, [])
  return today
}
