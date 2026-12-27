/**
 * access/enforce-encryption-tiers — the unlock session: which level keys
 * this tab holds right now, in memory only.
 *
 * - Secret: one unlock opens every Secret field for 15 minutes, counted
 *   from the unlock (using a field does not extend it).
 * - YubiKey: kept a few minutes after each use, then dropped; opening a
 *   YubiKey field again asks for the key. Refused outside the installed
 *   app: the web page is served by the server, and a server compromised
 *   while running could trap it (the security model's accepted trade-off
 *   covers Secret fields only).
 * - Everything is dropped when the page is hidden (screen sleep, tab or
 *   app switched away), and on sign-out.
 *
 * Keys are non-extractable `CryptoKey`s: nothing in the page can read
 * them out, and nothing is ever written to localStorage or IndexedDB.
 */
import { CryptoError } from './errors'
import { importDataKey, type Level } from './keys'
import { wipe } from './bytes'

export const SECRET_TTL_MS = 15 * 60 * 1000
export const YUBIKEY_TTL_MS = 3 * 60 * 1000

interface Held {
  key: CryptoKey
  kv: number
  expiresAt: number
}

export interface UnlockedKey {
  key: CryptoKey
  kv: number
}

export interface SessionOptions {
  now?: () => number
  /** Whether this runs in the installed app (Tauri), not a browser. */
  installedApp?: () => boolean
}

/** Tauri 2 injects this global into its webview. */
export function isInstalledApp(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}

/** The iPhone and iPad app (an iPad says "Macintosh" too, with touch). */
export function isIosApp(): boolean {
  if (!isInstalledApp() || typeof navigator === 'undefined') return false
  const ua = navigator.userAgent
  return /iPhone|iPad|iPod/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1)
}

export class UnlockSession {
  private held = new Map<Level, Held>()
  private listeners = new Set<() => void>()
  private readonly now: () => number
  private readonly installedApp: () => boolean

  constructor(opts: SessionOptions = {}) {
    this.now = opts.now ?? (() => Date.now())
    this.installedApp = opts.installedApp ?? isInstalledApp
  }

  /** Whether `level` may be unlocked here at all. */
  canUnlock(level: Level): boolean {
    return level === 'secret' || this.installedApp()
  }

  /** Hold `rawKey` (wiped here) as `level`'s key at version `kv`. */
  async unlock(level: Level, rawKey: Uint8Array, kv: number): Promise<void> {
    try {
      if (!this.canUnlock(level)) throw new CryptoError('YUBIKEY_NEEDS_APP')
      const key = await importDataKey(rawKey)
      const ttl = level === 'secret' ? SECRET_TTL_MS : YUBIKEY_TTL_MS
      this.held.set(level, { key, kv, expiresAt: this.now() + ttl })
    } finally {
      wipe(rawKey)
    }
    this.emit()
  }

  /** The key of `level` if still held. A YubiKey key's few minutes
   *  restart on each use. */
  get(level: Level): UnlockedKey | null {
    const h = this.held.get(level)
    if (!h) return null
    if (this.now() >= h.expiresAt) {
      this.lock(level)
      return null
    }
    if (level === 'yubikey') h.expiresAt = this.now() + YUBIKEY_TTL_MS
    return { key: h.key, kv: h.kv }
  }

  /** Like `get`, but `LOCKED` when the level is not open. */
  require(level: Level): UnlockedKey {
    const k = this.get(level)
    if (!k) throw new CryptoError('LOCKED', `${level} is locked`)
    return k
  }

  isUnlocked(level: Level): boolean {
    const h = this.held.get(level)
    return !!h && this.now() < h.expiresAt
  }

  /** Milliseconds left on `level`, 0 when locked. */
  remainingMs(level: Level): number {
    const h = this.held.get(level)
    return h ? Math.max(0, h.expiresAt - this.now()) : 0
  }

  /** Drop the keys whose time is up, without counting as a use (unlike
   *  `get`, which restarts a YubiKey key's few minutes). */
  sweep(): void {
    for (const [level, h] of this.held) {
      if (this.now() >= h.expiresAt) this.lock(level)
    }
  }

  lock(level: Level): void {
    if (this.held.delete(level)) this.emit()
  }

  lockAll(): void {
    if (this.held.size === 0) return
    this.held.clear()
    this.emit()
  }

  /** Called on every lock and unlock (to re-render). */
  subscribe(listener: () => void): () => void {
    this.listeners.add(listener)
    return () => this.listeners.delete(listener)
  }

  private emit(): void {
    for (const l of this.listeners) l()
  }
}

/** The tab's one session. */
export const unlockSession = new UnlockSession()

/**
 * Drop every key when the page is hidden (screen sleep, app switched,
 * tab left) or frozen, and check the clock once a second so an expired
 * key goes even if nothing asks for it. Returns the uninstall.
 */
export function installAutoLock(session: UnlockSession = unlockSession, doc: Document = document): () => void {
  const onHidden = () => {
    if (doc.visibilityState === 'hidden') session.lockAll()
  }
  const onLeave = () => session.lockAll()
  doc.addEventListener('visibilitychange', onHidden)
  doc.addEventListener('freeze', onLeave)
  window.addEventListener('pagehide', onLeave)
  // `sweep`, not `get`: a check is not a use, or the YubiKey key would
  // never expire while the page stays visible.
  const timer = window.setInterval(() => session.sweep(), 1000)
  return () => {
    doc.removeEventListener('visibilitychange', onHidden)
    doc.removeEventListener('freeze', onLeave)
    window.removeEventListener('pagehide', onLeave)
    window.clearInterval(timer)
  }
}
