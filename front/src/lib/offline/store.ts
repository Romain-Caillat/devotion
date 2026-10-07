/**
 * platform/work-offline, step 2 — the account's local vault.
 *
 * One durable store per account on this device: what was read (for
 * offline reading) and what waits for the server (outbox, page bodies,
 * kept versions). On the web it is one IndexedDB database per account
 * (`devotion-<userId>`); the installed app plugs its own backend
 * (SQLite + OS keychain, `tauriVault.ts`) behind `openVault`.
 *
 * Encryption: every record value is sealed with AES-256-GCM under a
 * per-account, per-device random key (`K_cache`), additional data
 * `devotion/cache/v1|<store>|<id>`, so a record cannot be moved to
 * another slot. Ids stay in clear. `K_cache` is a non-extractable
 * `CryptoKey` kept in the database itself (structured clone keeps it
 * non-extractable): it protects against other pages and scripts, not
 * against a copy of the browser profile (owner decision "clé du cache
 * dans le navigateur"). It is independent of the Secret / YubiKey keys:
 * protected envelopes are stored as received, never opened.
 *
 * Policy chokepoint: a write into `blocks`, `queries` or a held (not
 * pending) `live_docs` copy for a block whose policy is `'never'` is
 * silently refused, here and nowhere else. Pending page bodies are
 * edits waiting for the server, not a read cache: they are never
 * refused (refusing would drop unsent work without a word).
 *
 * Writes of one vault run strictly in order (one chain): a kept
 * version written before a queue deletes its own copy always lands
 * first. After a write failed, deletes are withheld for the rest of
 * the session: a copy may be left twice, never lost.
 */

export type StoreName = 'blocks' | 'queries' | 'live_docs' | 'outbox' | 'kept' | 'meta'

export const STORE_NAMES: readonly StoreName[] = [
  'blocks',
  'queries',
  'live_docs',
  'outbox',
  'kept',
  'meta',
]

export interface Vault {
  get<T>(store: StoreName, id: string): Promise<T | undefined>
  put<T>(store: StoreName, id: string, value: T): Promise<void>
  delete(store: StoreName, id: string): Promise<void>
  list<T>(store: StoreName): Promise<Array<{ id: string; value: T }>>
  clear(stores: StoreName[]): Promise<void>
}

export type StoragePolicy = 'always' | 'visited' | 'never'

/** The account a vault belongs to, and how to drop it for good. */
interface VaultInternals {
  userId?: string
  close?: () => void
}

type VaultWithInternals = Vault & VaultInternals

// ----- policy chokepoint -----

let policyResolver: (blockId: string) => StoragePolicy = () => 'visited'

export function setStoragePolicyResolver(fn: (blockId: string) => StoragePolicy): void {
  policyResolver = fn
}

function policyOf(id: string): StoragePolicy {
  try {
    return policyResolver(id)
  } catch {
    return 'visited'
  }
}

/** True when this write would leave a trace of a `'never'` block. */
function refused(store: StoreName, id: string, value: unknown): boolean {
  if (store === 'blocks') return policyOf(id) === 'never'
  if (store === 'live_docs') {
    const pending = !!(value && typeof value === 'object' && (value as { pending?: unknown }).pending)
    return !pending && policyOf(id) === 'never'
  }
  // A kept answer (`queries`) or a pinned question's answer (`meta`)
  // names the blocks it was read from: one "never" among them refuses it.
  if (store === 'queries' || store === 'meta') {
    const ids = (value as { blockIds?: unknown } | null)?.blockIds
    return Array.isArray(ids) && ids.some((b) => typeof b === 'string' && policyOf(b) === 'never')
  }
  return false
}

function guarded(inner: VaultWithInternals): VaultWithInternals {
  return {
    ...inner,
    get: (s, id) => inner.get(s, id),
    list: (s) => inner.list(s),
    delete: (s, id) => inner.delete(s, id),
    clear: (s) => inner.clear(s),
    put: async (store, id, value) => {
      if (refused(store, id, value)) return
      await inner.put(store, id, value)
    },
  }
}

// ----- value encoding (JSON, with byte arrays) -----

export function toBase64(bytes: Uint8Array): string {
  let s = ''
  for (let i = 0; i < bytes.length; i += 0x8000) {
    s += String.fromCharCode(...bytes.subarray(i, i + 0x8000))
  }
  return btoa(s)
}

export function fromBase64(text: string): Uint8Array {
  const s = atob(text)
  const out = new Uint8Array(s.length)
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i)
  return out
}

function encodeValue(value: unknown): string {
  return JSON.stringify(value, (_k, v: unknown) =>
    v instanceof Uint8Array ? { __u8: toBase64(v) } : v,
  )
}

function decodeValue<T>(text: string): T {
  return JSON.parse(text, (_k, v: unknown) =>
    v && typeof v === 'object' && typeof (v as { __u8?: unknown }).__u8 === 'string'
      ? fromBase64((v as { __u8: string }).__u8)
      : v,
  ) as T
}

// ----- in-memory vault (tests, guests, storage unavailable) -----

export function memoryVault(): Vault {
  const stores = new Map<StoreName, Map<string, string>>(STORE_NAMES.map((s) => [s, new Map()]))
  const inner: VaultWithInternals = {
    async get<T>(store: StoreName, id: string) {
      const raw = stores.get(store)!.get(id)
      return raw === undefined ? undefined : decodeValue<T>(raw)
    },
    async put(store, id, value) {
      stores.get(store)!.set(id, encodeValue(value))
    },
    async delete(store, id) {
      stores.get(store)!.delete(id)
    },
    async list<T>(store: StoreName) {
      return [...stores.get(store)!].map(([id, raw]) => ({ id, value: decodeValue<T>(raw) }))
    },
    async clear(list) {
      for (const s of list) stores.get(s)!.clear()
    },
  }
  return guarded(inner)
}

// ----- sealing and write order, shared by every durable backend -----

export const VAULT_DB_PREFIX = 'devotion-'
const DB_VERSION = 1
/** Reserved `meta` id of the cache key; never listed, never cleared. */
const CACHE_KEY_ID = '__k_cache'
const AAD_PREFIX = 'devotion/cache/v1'

/** A record value as stored: AES-256-GCM under `K_cache`. */
export interface Sealed {
  v: 1
  iv: Uint8Array
  ct: ArrayBuffer | Uint8Array
}

/**
 * What a durable backend stores: sealed records, by store and id, and
 * nothing else. It never sees a clear value nor the cache key; sealing,
 * the reserved id and the write order are `sealedVault`'s.
 */
export interface SealedStore {
  get(store: StoreName, id: string): Promise<unknown>
  put(store: StoreName, id: string, sealed: Sealed): Promise<void>
  delete(store: StoreName, id: string): Promise<void>
  list(store: StoreName): Promise<Array<{ id: string; raw: unknown }>>
  /** Empty these stores (the cache key, where kept inside, stays). */
  clear(stores: StoreName[]): Promise<void>
}

const encoder = new TextEncoder()
const decoder = new TextDecoder()
const aad = (store: StoreName, id: string) => encoder.encode(`${AAD_PREFIX}|${store}|${id}`)

/** The account's vault over `raw`, every value sealed under `key`
 *  (additional data `devotion/cache/v1|<store>|<id>`). */
export function sealedVault(
  userId: string,
  key: CryptoKey,
  raw: SealedStore,
  close?: () => void,
): Vault & VaultInternals {
  const seal = async (store: StoreName, id: string, value: unknown): Promise<Sealed> => {
    const iv = crypto.getRandomValues(new Uint8Array(12))
    const ct = await crypto.subtle.encrypt(
      { name: 'AES-GCM', iv, additionalData: aad(store, id) },
      key,
      encoder.encode(encodeValue(value)),
    )
    return { v: 1, iv, ct }
  }
  const open = async <T>(store: StoreName, id: string, sealed: unknown): Promise<T | undefined> => {
    const s = sealed as Partial<Sealed> | undefined
    if (!s || !s.iv || !ArrayBuffer.isView(s.iv) || !s.ct) return undefined
    try {
      const clear = await crypto.subtle.decrypt(
        { name: 'AES-GCM', iv: s.iv as Uint8Array<ArrayBuffer>, additionalData: aad(store, id) },
        key,
        s.ct as ArrayBuffer,
      )
      return decodeValue<T>(decoder.decode(clear))
    } catch {
      // Sealed under another key, or tampered with: as if absent.
      return undefined
    }
  }

  // One ordered chain for every write (see the header).
  let chain: Promise<void> = Promise.resolve()
  let writeFailed = false
  const enqueue = (op: () => Promise<void>, isDelete = false): Promise<void> => {
    const run = chain.then(async () => {
      if (isDelete && writeFailed) return
      try {
        await op()
      } catch (err) {
        writeFailed = true
        throw err
      }
    })
    chain = run.catch(() => undefined)
    return run
  }
  const reserved = (store: StoreName, id: string) => store === 'meta' && id === CACHE_KEY_ID

  return {
    userId,
    close,
    async get<T>(store: StoreName, id: string) {
      if (reserved(store, id)) return undefined
      await chain
      return open<T>(store, id, await raw.get(store, id))
    },
    put(store, id, value) {
      if (reserved(store, id)) return Promise.reject(new Error('reserved id'))
      return enqueue(async () => raw.put(store, id, await seal(store, id, value)))
    },
    delete(store, id) {
      if (reserved(store, id)) return Promise.resolve()
      return enqueue(() => raw.delete(store, id), true)
    },
    async list<T>(store: StoreName) {
      await chain
      const out: Array<{ id: string; value: T }> = []
      for (const row of await raw.list(store)) {
        if (reserved(store, row.id)) continue
        const value = await open<T>(store, row.id, row.raw)
        if (value !== undefined) out.push({ id: row.id, value })
      }
      return out
    },
    clear(list) {
      return enqueue(() => raw.clear(list))
    },
  }
}

// ----- IndexedDB vault -----

function req<T>(r: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    r.onsuccess = () => resolve(r.result)
    r.onerror = () => reject(r.error)
  })
}

function txDone(tx: IDBTransaction): Promise<void> {
  return new Promise((resolve, reject) => {
    tx.oncomplete = () => resolve()
    tx.onerror = () => reject(tx.error)
    tx.onabort = () => reject(tx.error ?? new Error('transaction aborted'))
  })
}

function openDb(name: string): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const r = indexedDB.open(name, DB_VERSION)
    r.onupgradeneeded = () => {
      for (const s of STORE_NAMES) {
        if (!r.result.objectStoreNames.contains(s)) r.result.createObjectStore(s)
      }
    }
    r.onsuccess = () => resolve(r.result)
    r.onerror = () => reject(r.error)
    r.onblocked = () => reject(new Error('vault database blocked'))
  })
}

const isCryptoKey = (v: unknown): v is CryptoKey =>
  !!v && typeof v === 'object' && 'algorithm' in v && 'usages' in v

/** The account's cache key: the stored one, or a new one stored at once
 *  (two tabs racing both keep the first one written). */
async function cacheKey(db: IDBDatabase): Promise<CryptoKey> {
  const existing = await req(db.transaction('meta').objectStore('meta').get(CACHE_KEY_ID))
  if (isCryptoKey(existing)) return existing
  const fresh = await crypto.subtle.generateKey({ name: 'AES-GCM', length: 256 }, false, [
    'encrypt',
    'decrypt',
  ])
  const tx = db.transaction('meta', 'readwrite')
  const store = tx.objectStore('meta')
  let chosen: CryptoKey = fresh
  const r = store.get(CACHE_KEY_ID)
  r.onsuccess = () => {
    if (isCryptoKey(r.result)) chosen = r.result
    else store.put(fresh, CACHE_KEY_ID)
  }
  await txDone(tx)
  return chosen
}

let persistAsked = false
function askPersistentStorage() {
  if (persistAsked) return
  persistAsked = true
  try {
    void navigator.storage?.persist?.().catch(() => undefined)
  } catch {
    // Not offered by this browser: the pending counter keeps it visible.
  }
}

async function openIndexedDbVault(userId: string): Promise<VaultWithInternals> {
  if (typeof indexedDB === 'undefined') throw new Error('IndexedDB unavailable')
  const db = await openDb(`${VAULT_DB_PREFIX}${userId}`)
  const key = await cacheKey(db)
  askPersistentStorage()

  const raw: SealedStore = {
    get: (store, id) => req(db.transaction(store).objectStore(store).get(id)),
    async put(store, id, sealed) {
      const tx = db.transaction(store, 'readwrite')
      tx.objectStore(store).put(sealed, id)
      await txDone(tx)
    },
    async delete(store, id) {
      const tx = db.transaction(store, 'readwrite')
      tx.objectStore(store).delete(id)
      await txDone(tx)
    },
    async list(store) {
      const os = db.transaction(store).objectStore(store)
      const [keys, values] = await Promise.all([req(os.getAllKeys()), req(os.getAll())])
      return keys.map((k, i) => ({ id: String(k), raw: values[i] }))
    },
    async clear(list) {
      const tx = db.transaction([...list], 'readwrite')
      for (const s of list) {
        const os = tx.objectStore(s)
        if (s !== 'meta') {
          os.clear()
          continue
        }
        // The cache key stays: what waits to be sent is sealed under it.
        const keys = os.getAllKeys()
        keys.onsuccess = () => {
          for (const k of keys.result) if (k !== CACHE_KEY_ID) os.delete(k)
        }
      }
      await txDone(tx)
    },
  }
  return sealedVault(userId, key, raw, () => db.close())
}

async function forgetIndexedDbVault(userId: string): Promise<void> {
  if (typeof indexedDB === 'undefined') return
  await req(indexedDB.deleteDatabase(`${VAULT_DB_PREFIX}${userId}`))
}

// ----- backend seam and the current account's vault -----

/** How a vault is opened on this platform, and how it is dropped for
 *  good (`forget`: records and cache key). The web uses IndexedDB; the
 *  installed app registers SQLite + the OS keychain (`tauriVault.ts`). */
export type VaultBackend = ((userId: string) => Promise<Vault & VaultInternals>) & {
  forget?: (userId: string) => Promise<void>
}

const indexedDbBackend: VaultBackend = Object.assign(openIndexedDbVault, { forget: forgetIndexedDbVault })

let backend: VaultBackend = indexedDbBackend

export function setVaultBackend(next: VaultBackend | null): void {
  backend = next ?? indexedDbBackend
}

/** Open (or create) the vault of `userId` on this device. */
export async function openVault(userId: string): Promise<Vault> {
  const inner = await backend(userId)
  return guarded({ ...inner, userId })
}

let current: Vault | null = null

/** A paired restricted device (wall screen) owns the slot while it is
 *  on screen: its own vault, never an account's. `vault` is null until
 *  the device vault is open (nothing is kept meanwhile). */
let deviceSlot: { vault: Vault | null; ready: Promise<Vault | null> } | null = null

/** Give the slot to the device vault (`ready`), or back to the
 *  account (null). */
export function setDeviceSlot(ready: Promise<Vault | null> | null): void {
  if (!ready) {
    deviceSlot = null
    return
  }
  const slot: { vault: Vault | null; ready: Promise<Vault | null> } = { vault: null, ready }
  deviceSlot = slot
  void ready.then(
    (v) => {
      if (deviceSlot === slot) slot.vault = v
    },
    () => undefined,
  )
}

/** True while a paired device owns the vault slot of this tab. */
export function deviceSlotActive(): boolean {
  return deviceSlot !== null
}

/** The vault of the account signed in (or opened offline) in this tab,
 *  or the paired device's while it is on screen. */
export function currentVault(): Vault | null {
  if (deviceSlot) return deviceSlot.vault
  return current
}

export function setCurrentVault(vault: Vault | null): void {
  current = vault
}

let ready: Promise<Vault | null> = Promise.resolve(null)

/** The current account's vault once it is open (null: nobody). */
export function whenVaultReady(): Promise<Vault | null> {
  return deviceSlot ? deviceSlot.ready : ready
}

const readyListeners = new Set<() => void>()

/** Set by the account activation (`vaultSession.ts`). */
export function setVaultReady(next: Promise<Vault | null>): void {
  ready = next
  ;[...readyListeners].forEach((l) => l())
}

/** The vault the next account activation opens, or null after
 *  `timeoutMs`. For a read issued at start, before the offline session
 *  has opened the last account's vault. */
export function nextVaultReady(timeoutMs: number): Promise<Vault | null> {
  return new Promise((resolve) => {
    const onReady = () => {
      readyListeners.delete(onReady)
      clearTimeout(timer)
      whenVaultReady().then(resolve, () => resolve(null))
    }
    const timer = setTimeout(() => {
      readyListeners.delete(onReady)
      resolve(null)
    }, timeoutMs)
    readyListeners.add(onReady)
  })
}

// ----- wipes (owner decision "déconnexion", appendix "Encryption") -----

/** What was read: dropped on sign-out and on a refused refresh. */
export const READ_CACHE_STORES: StoreName[] = ['blocks', 'queries', 'meta']

/** A 401 on refresh: drop what was read; keep what waits to be sent,
 *  kept versions, page bodies and the cache key. */
export async function wipeReadCache(vault: Vault): Promise<void> {
  await vault.clear(READ_CACHE_STORES)
}

/** An explicit sign-out: drop what was read, held page copies included;
 *  keep only what waits to be sent (outbox, pending page bodies) and
 *  kept versions, for the next sign-in of this account here. */
export async function wipeOnSignOut(vault: Vault): Promise<void> {
  await vault.clear(READ_CACHE_STORES)
  const docs = await vault.list<{ pending?: boolean }>('live_docs')
  await Promise.all(docs.filter((d) => !d.value.pending).map((d) => vault.delete('live_docs', d.id)))
}

/** An explicit revocation ("forget this device", device revoked): the
 *  whole vault goes, cache key included. */
export async function forgetAccountOnDevice(userId: string): Promise<void> {
  const vault = current as (Vault & VaultInternals) | null
  if (vault?.userId === userId) {
    vault.close?.()
    current = null
  }
  const device = deviceSlot?.vault as (Vault & VaultInternals) | null | undefined
  if (device?.userId === userId) {
    device.close?.()
    deviceSlot = null
  }
  await backend.forget?.(userId)
}

/** Test-only. */
export function resetStoreForTests(): void {
  current = null
  deviceSlot = null
  ready = Promise.resolve(null)
  backend = indexedDbBackend
  policyResolver = () => 'visited'
}
