import type { AuthUser } from './api'

/**
 * platform/work-offline — the last account signed in on this device, so
 * a cold start without network can open that account's shell (and its
 * vault) instead of the sign-in screen. Only what the shell needs to
 * show whose it is: never a token, never a secret, not even the email.
 *
 * It lives in a tiny, unencrypted IndexedDB database of its own
 * (`devotion-meta`; the app's SQLite meta vault in the installed app):
 * an account's vault cannot be chosen before knowing the account. `loadLastAccount` runs once at boot, before the first
 * render; reads are then synchronous from memory and writes go through.
 * The localStorage copy of step 1 (`devotion:last-account`) is moved in
 * on the first load.
 */
export interface LastAccount {
  id: string
  /** The name the account menu shows (the name, else the email). */
  name: string
  language: string | null
}

/** The step 1 localStorage key, moved into `devotion-meta` once. */
export const LAST_ACCOUNT_KEY = 'devotion:last-account'
export const META_DB = 'devotion-meta'
const STORE = 'accounts'
const ID = 'last'

let mirror: LastAccount | null = null

function parse(raw: unknown): LastAccount | null {
  const parsed = raw as Partial<LastAccount> | null
  if (!parsed || typeof parsed !== 'object' || typeof parsed.id !== 'string' || !parsed.id) return null
  return {
    id: parsed.id,
    name: typeof parsed.name === 'string' ? parsed.name : '',
    language: typeof parsed.language === 'string' ? parsed.language : null,
  }
}

let dbPromise: Promise<IDBDatabase> | null = null
function db(): Promise<IDBDatabase> {
  if (typeof indexedDB === 'undefined') return Promise.reject(new Error('IndexedDB unavailable'))
  dbPromise ??= new Promise<IDBDatabase>((resolve, reject) => {
    const r = indexedDB.open(META_DB, 1)
    r.onupgradeneeded = () => r.result.createObjectStore(STORE)
    r.onsuccess = () => resolve(r.result)
    r.onerror = () => reject(r.error)
  }).catch((err: unknown) => {
    dbPromise = null
    throw err
  })
  return dbPromise
}

async function idbWrite(value: LastAccount | null): Promise<void> {
  const d = await db()
  await new Promise<void>((resolve, reject) => {
    const tx = d.transaction(STORE, 'readwrite')
    if (value) tx.objectStore(STORE).put(value, ID)
    else tx.objectStore(STORE).delete(ID)
    tx.oncomplete = () => resolve()
    tx.onerror = () => reject(tx.error)
  })
}

async function idbRead(): Promise<unknown> {
  const d = await db()
  return new Promise<unknown>((resolve, reject) => {
    const r = d.transaction(STORE).objectStore(STORE).get(ID)
    r.onsuccess = () => resolve(r.result)
    r.onerror = () => reject(r.error)
  })
}

/** Where the record is kept: IndexedDB on the web, the app's SQLite
 *  meta vault in the installed app (`offline/tauriVault.ts`). */
export interface LastAccountStore {
  read(): Promise<unknown>
  write(value: LastAccount | null): Promise<void>
}

const indexedDbStore: LastAccountStore = { read: idbRead, write: idbWrite }
let backing: LastAccountStore = indexedDbStore

/** Chosen at boot, before `loadLastAccount`. null: back to IndexedDB. */
export function setLastAccountStore(next: LastAccountStore | null): void {
  backing = next ?? indexedDbStore
}

const write = (value: LastAccount | null) => backing.write(value)

/** Read the last account into memory (once at boot). */
export async function loadLastAccount(): Promise<LastAccount | null> {
  let legacy: LastAccount | null = null
  try {
    const raw = localStorage.getItem(LAST_ACCOUNT_KEY)
    if (raw) legacy = parse(JSON.parse(raw))
  } catch {
    legacy = null
  }
  try {
    mirror = parse(await backing.read())
    if (legacy && !mirror) {
      await write(legacy)
      mirror = legacy
    }
    if (legacy) localStorage.removeItem(LAST_ACCOUNT_KEY)
  } catch {
    // No IndexedDB: the step 1 copy still says who it was.
    mirror = mirror ?? legacy
  }
  return mirror
}

export function rememberLastAccount(user: AuthUser): void {
  const account: LastAccount = {
    id: user.id,
    name: user.name?.trim() || user.email,
    language: user.language ?? null,
  }
  mirror = account
  // Storage full or blocked: the next offline start shows the spinner.
  void write(account).catch(() => undefined)
}

export function readLastAccount(): LastAccount | null {
  return mirror
}

export function forgetLastAccount(): Promise<void> {
  mirror = null
  return write(null).catch(() => undefined)
}

/** Test-only. */
export async function resetLastAccountForTests(): Promise<void> {
  mirror = null
  await write(null).catch(() => undefined)
}
