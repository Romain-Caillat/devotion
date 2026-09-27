import { useEffect, useState, useSyncExternalStore } from 'react'
import type { Level } from './keys'
import { type UnlockSession, unlockSession } from './session'

/**
 * access/enforce-encryption-tiers — re-render on every lock and unlock.
 * Returns which levels are open. `tickMs` also re-renders on a clock
 * while a level is open, for a countdown.
 */
export function useUnlockSession(
  opts: { session?: UnlockSession; tickMs?: number } = {},
): { secret: boolean; yubikey: boolean; session: UnlockSession } {
  const session = opts.session ?? unlockSession
  const snapshot = useSyncExternalStore(
    (cb) => session.subscribe(cb),
    () => `${session.isUnlocked('secret')}|${session.isUnlocked('yubikey')}`,
  )
  const [secret, yubikey] = snapshot.split('|').map((s) => s === 'true')
  const anyOpen = secret || yubikey
  const [, setTick] = useState(0)
  useEffect(() => {
    if (!opts.tickMs || !anyOpen) return
    const id = window.setInterval(() => setTick((n) => n + 1), opts.tickMs)
    return () => window.clearInterval(id)
  }, [opts.tickMs, anyOpen])
  return { secret, yubikey, session }
}

/** Whether `level` is open, re-rendering when that changes. */
export function useLevelUnlocked(level: Level, session: UnlockSession = unlockSession): boolean {
  const state = useUnlockSession({ session })
  return state[level]
}
