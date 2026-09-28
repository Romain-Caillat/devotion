/**
 * platform/work-offline — the installed app's vault backend.
 *
 * Records live in SQLite on the Rust side (src-tauri/src/vault.rs), one
 * file per vault, same logical stores as the web. Sealing stays here and
 * is the web's (`sealedVault`): AES-256-GCM, same additional data, so
 * the Rust side only ever holds `iv || ciphertext`. The cache key comes
 * from the OS keychain once per opening and is imported at once as a
 * non-extractable `CryptoKey`; its raw bytes are wiped.
 *
 * Also the installed app's `devotion-meta` (the last account signed in
 * here, unencrypted by design: it picks the vault) and the space taken.
 */

import { setLastAccountStore, type LastAccountStore } from '../lastAccount'
import { tauriInvoke, type Invoke } from '../tauri'
import {
  fromBase64,
  sealedVault,
  setVaultBackend,
  toBase64,
  type Sealed,
  type SealedStore,
  type VaultBackend,
} from './store'

const IV_LENGTH = 12
/** Vault name of the installed app's `devotion-meta`. Never an account
 *  id (UUIDs) nor a device vault (`device-<id>`). */
export const META_VAULT = '__meta'

function pack(sealed: Sealed): string {
  const ct = sealed.ct instanceof Uint8Array ? sealed.ct : new Uint8Array(sealed.ct)
  const out = new Uint8Array(sealed.iv.length + ct.length)
  out.set(sealed.iv, 0)
  out.set(ct, sealed.iv.length)
  return toBase64(out)
}

function unpack(raw: string | null | undefined): Sealed | undefined {
  if (!raw) return undefined
  const bytes = fromBase64(raw)
  if (bytes.length <= IV_LENGTH) return undefined
  return { v: 1, iv: bytes.slice(0, IV_LENGTH), ct: bytes.slice(IV_LENGTH) }
}

/** The vault backend over the app's commands. */
export function tauriVaultBackend(invoke: Invoke): VaultBackend {
  const open = async (name: string) => {
    await invoke('vault_open', { name })
    const rawKey = fromBase64(await invoke<string>('vault_key', { name }))
    let key: CryptoKey
    try {
      key = await crypto.subtle.importKey('raw', rawKey as Uint8Array<ArrayBuffer>, { name: 'AES-GCM' }, false, ['encrypt', 'decrypt'])
    } finally {
      rawKey.fill(0)
    }
    const store: SealedStore = {
      get: async (s, id) => unpack(await invoke<string | null>('vault_get', { name, store: s, id })),
      put: (s, id, sealed) => invoke('vault_put', { name, store: s, id, value: pack(sealed) }),
      delete: (s, id) => invoke('vault_delete', { name, store: s, id }),
      list: async (s) =>
        (await invoke<Array<[string, string]>>('vault_list', { name, store: s })).map(([id, raw]) => ({
          id,
          raw: unpack(raw),
        })),
      clear: (stores) => invoke('vault_clear', { name, stores }),
    }
    return sealedVault(name, key, store)
  }
  return Object.assign(open, {
    forget: (name: string) => invoke<void>('vault_forget', { name }),
  })
}

const encoder = new TextEncoder()
const decoder = new TextDecoder()
const LAST_ID = 'last'

/** The last-account record in the app's meta vault (plain JSON). */
export function tauriLastAccountStore(invoke: Invoke): LastAccountStore {
  return {
    async read() {
      await invoke('vault_open', { name: META_VAULT })
      const raw = await invoke<string | null>('vault_get', { name: META_VAULT, store: 'accounts', id: LAST_ID })
      return raw ? (JSON.parse(decoder.decode(fromBase64(raw))) as unknown) : null
    },
    async write(value) {
      // Only an opening creates a vault file on the Rust side.
      await invoke('vault_open', { name: META_VAULT })
      if (!value) {
        await invoke('vault_delete', { name: META_VAULT, store: 'accounts', id: LAST_ID })
        return
      }
      const bytes = encoder.encode(JSON.stringify(value))
      await invoke('vault_put', { name: META_VAULT, store: 'accounts', id: LAST_ID, value: toBase64(bytes) })
    },
  }
}

/** Bytes the app's vault files take on disk; null when it cannot say. */
export async function tauriVaultUsage(invoke: Invoke): Promise<number | null> {
  try {
    const bytes = await invoke<number>('vault_usage')
    return typeof bytes === 'number' ? bytes : null
  } catch {
    return null
  }
}

/** At boot, in the installed app only: its vaults and its meta record
 *  move from the webview's IndexedDB to SQLite + the OS keychain. */
export function installTauriStorage(invoke: Invoke): void {
  setVaultBackend(tauriVaultBackend(invoke))
  setLastAccountStore(tauriLastAccountStore(invoke))
}

/** Boot: the installed app's storage when `__TAURI_INTERNALS__` is
 *  there, the web's IndexedDB otherwise. True when the app's was chosen. */
export function selectPlatformStorage(): boolean {
  const invoke = tauriInvoke()
  if (!invoke) return false
  installTauriStorage(invoke)
  return true
}
