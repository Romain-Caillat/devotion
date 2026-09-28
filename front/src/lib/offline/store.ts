/**
 * platform/work-offline — the account's local vault (shared contract).
 *
 * Minimal stub for the outbox lot: the contract types, an in-memory
 * vault, and the current account's vault. The vault lot provides the
 * encrypted IndexedDB backend (`openVault`) and the storage policy
 * chokepoint behind the same interface.
 */

export type StoreName = 'blocks' | 'queries' | 'live_docs' | 'outbox' | 'kept' | 'meta'

export interface Vault {
  get<T>(store: StoreName, id: string): Promise<T | undefined>
  put<T>(store: StoreName, id: string, value: T): Promise<void>
  delete(store: StoreName, id: string): Promise<void>
  list<T>(store: StoreName): Promise<Array<{ id: string; value: T }>>
  clear(stores: StoreName[]): Promise<void>
}

/** In-memory vault: tests and guests. Values are copied in and out,
 *  like a real store, so a caller never aliases what is stored. */
export function memoryVault(): Vault {
  const stores = new Map<StoreName, Map<string, unknown>>()
  const of = (s: StoreName) => {
    let m = stores.get(s)
    if (!m) stores.set(s, (m = new Map()))
    return m
  }
  return {
    async get<T>(store: StoreName, id: string) {
      const v = of(store).get(id)
      return v === undefined ? undefined : (structuredClone(v) as T)
    },
    async put<T>(store: StoreName, id: string, value: T) {
      of(store).set(id, structuredClone(value))
    },
    async delete(store: StoreName, id: string) {
      of(store).delete(id)
    },
    async list<T>(store: StoreName) {
      return [...of(store)].map(([id, value]) => ({ id, value: structuredClone(value) as T }))
    },
    async clear(names: StoreName[]) {
      names.forEach((s) => stores.delete(s))
    },
  }
}

let current: Vault | null = null

/** The signed-in (or offline) account's vault. */
export function currentVault(): Vault | null {
  return current
}

export function setCurrentVault(vault: Vault | null): void {
  current = vault
}
