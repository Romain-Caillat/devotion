import type { AuthUser } from './api'

/**
 * platform/work-offline — the last account signed in on this device, so
 * a cold start without network can open that account's shell instead of
 * the sign-in screen. Only what the shell needs to show whose it is:
 * never a token, never a secret, not even the email.
 */
export interface LastAccount {
  id: string
  /** The name the account menu shows (the name, else the email). */
  name: string
  language: string | null
}

export const LAST_ACCOUNT_KEY = 'devotion:last-account'

export function rememberLastAccount(user: AuthUser): void {
  const account: LastAccount = {
    id: user.id,
    name: user.name?.trim() || user.email,
    language: user.language ?? null,
  }
  try {
    localStorage.setItem(LAST_ACCOUNT_KEY, JSON.stringify(account))
  } catch {
    // Storage full or blocked: the next offline start shows the spinner.
  }
}

export function readLastAccount(): LastAccount | null {
  try {
    const raw = localStorage.getItem(LAST_ACCOUNT_KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as Partial<LastAccount> | null
    if (!parsed || typeof parsed.id !== 'string' || !parsed.id) return null
    return {
      id: parsed.id,
      name: typeof parsed.name === 'string' ? parsed.name : '',
      language: typeof parsed.language === 'string' ? parsed.language : null,
    }
  } catch {
    return null
  }
}

export function forgetLastAccount(): void {
  try {
    localStorage.removeItem(LAST_ACCOUNT_KEY)
  } catch {
    // Nothing to forget if storage is unreachable.
  }
}
