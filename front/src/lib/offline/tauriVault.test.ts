import 'fake-indexeddb/auto'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { loadLastAccount, readLastAccount, rememberLastAccount, setLastAccountStore } from '../lastAccount'
import { forgetAccountOnDevice, fromBase64, openVault, resetStoreForTests, wipeOnSignOut } from './store'
import { META_VAULT, selectPlatformStorage, tauriVaultBackend } from './tauriVault'

/** A stand-in for src-tauri/src/vault.rs: bytes by (vault, store, id),
 *  and one key per vault "in the keychain". */
function fakeRust() {
  const rows = new Map<string, Map<string, string>>()
  const keys = new Map<string, string>()
  const table = (name: string, store: string) => {
    const k = `${name}|${store}`
    if (!rows.has(k)) rows.set(k, new Map())
    return rows.get(k)!
  }
  const opened = new Set<string>()
  const invoke = vi.fn(async (cmd: string, a: Record<string, unknown> = {}): Promise<unknown> => {
    const name = a.name as string
    // Like vault.rs: only an opening creates a vault.
    if (['vault_get', 'vault_put', 'vault_delete', 'vault_list', 'vault_clear'].includes(cmd) && !opened.has(name)) {
      throw new Error('vault not open')
    }
    switch (cmd) {
      case 'vault_open':
        opened.add(name)
        return null
      case 'vault_key': {
        if (!keys.has(name)) {
          const raw = crypto.getRandomValues(new Uint8Array(32))
          keys.set(name, btoa(String.fromCharCode(...raw)))
        }
        return keys.get(name)
      }
      case 'vault_get':
        return table(name, a.store as string).get(a.id as string) ?? null
      case 'vault_put':
        table(name, a.store as string).set(a.id as string, a.value as string)
        return null
      case 'vault_delete':
        table(name, a.store as string).delete(a.id as string)
        return null
      case 'vault_list':
        return [...table(name, a.store as string)].sort(([x], [y]) => x.localeCompare(y))
      case 'vault_clear':
        for (const s of a.stores as string[]) table(name, s).clear()
        return null
      case 'vault_forget':
        opened.delete(name)
        for (const k of [...rows.keys()]) if (k.startsWith(`${name}|`)) rows.delete(k)
        keys.delete(name)
        return null
      case 'vault_usage':
        return 1234
      default:
        throw new Error(`command ${cmd} not allowed`)
    }
  })
  /** Everything the Rust side holds for `name`, decoded as text. */
  const dump = (name: string) =>
    [...rows]
      .filter(([k]) => k.startsWith(`${name}|`))
      .flatMap(([, m]) => [...m.values()])
      .map((v) => new TextDecoder('latin1').decode(fromBase64(v)))
      .join('\n')
  return { invoke, rows, keys, dump, typed: invoke as unknown as <T>(c: string, a?: Record<string, unknown>) => Promise<T> }
}

const USER = '3f2b8c1e-0000-4000-8000-000000000001'

afterEach(() => {
  resetStoreForTests()
  setLastAccountStore(null)
  delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__
})

describe('the installed app vault (SQLite + keychain, mocked invoke)', () => {
  it('round-trips values and hands the Rust side only sealed bytes', async () => {
    const rust = fakeRust()
    const vault = await tauriVaultBackend(rust.typed)(USER)
    const secret = 'Montant du loyer 1234 euros'
    await vault.put('blocks', 'b1', { title: secret, bytes: new Uint8Array([1, 2, 3]) })
    await vault.put('outbox', '1', { op: 'patch', value: secret })
    expect(await vault.get('blocks', 'b1')).toEqual({ title: secret, bytes: new Uint8Array([1, 2, 3]) })
    expect((await vault.list('outbox')).map((r) => r.id)).toEqual(['1'])
    expect(rust.dump(USER)).not.toContain('loyer')
    expect(rust.dump(USER)).not.toContain('patch')
    await vault.delete('blocks', 'b1')
    expect(await vault.get('blocks', 'b1')).toBeUndefined()
  })

  it('binds each record to its slot: a value moved to another id reads as absent', async () => {
    const rust = fakeRust()
    const vault = await tauriVaultBackend(rust.typed)(USER)
    await vault.put('blocks', 'a', { v: 1 })
    const sealed = rust.rows.get(`${USER}|blocks`)!.get('a')!
    rust.rows.get(`${USER}|blocks`)!.set('b', sealed)
    expect(await vault.get('blocks', 'b')).toBeUndefined()
    expect(await vault.get('blocks', 'a')).toEqual({ v: 1 })
  })

  it('reads nothing under a new keychain key (key lost or replaced)', async () => {
    const rust = fakeRust()
    const first = await tauriVaultBackend(rust.typed)(USER)
    await first.put('kept', 'k', { v: 1 })
    rust.keys.clear()
    const again = await tauriVaultBackend(rust.typed)(USER)
    expect(await again.get('kept', 'k')).toBeUndefined()
    expect(await again.list('kept')).toEqual([])
  })

  it('keeps what waits to be sent at sign-out, like the web', async () => {
    const rust = fakeRust()
    const vault = await tauriVaultBackend(rust.typed)(USER)
    await vault.put('blocks', 'b', { v: 1 })
    await vault.put('outbox', '1', { v: 2 })
    await vault.put('live_docs', 'p1', { pending: true })
    await vault.put('live_docs', 'p2', { pending: false })
    await wipeOnSignOut(vault)
    expect(await vault.list('blocks')).toEqual([])
    expect((await vault.list('outbox')).length).toBe(1)
    expect((await vault.list('live_docs')).map((d) => d.id)).toEqual(['p1'])
  })
})

describe('storage chosen at boot', () => {
  it('stays on IndexedDB in a browser', async () => {
    expect(selectPlatformStorage()).toBe(false)
    const vault = await openVault(USER)
    await vault.put('blocks', 'b', { v: 1 })
    expect(await vault.get('blocks', 'b')).toEqual({ v: 1 })
  })

  it('uses the app commands when __TAURI_INTERNALS__ is there, forget included', async () => {
    const rust = fakeRust()
    ;(window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = { invoke: rust.invoke }
    expect(selectPlatformStorage()).toBe(true)
    const vault = await openVault(USER)
    await vault.put('outbox', '1', { v: 1 })
    expect(rust.invoke).toHaveBeenCalledWith('vault_key', { name: USER })
    expect(rust.rows.get(`${USER}|outbox`)?.size).toBe(1)
    await forgetAccountOnDevice(USER)
    expect(rust.invoke).toHaveBeenCalledWith('vault_forget', { name: USER })
    expect(rust.keys.has(USER)).toBe(false)
    expect(rust.rows.get(`${USER}|outbox`)).toBeUndefined()
    // A write still held by the old vault object leaves no trace.
    await expect(vault.put('blocks', 'late', { v: 1 })).rejects.toThrow()
    expect(rust.rows.get(`${USER}|blocks`)?.size ?? 0).toBe(0)
  })

  it('keeps the last account in the app meta vault', async () => {
    const rust = fakeRust()
    ;(window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = { invoke: rust.invoke }
    selectPlatformStorage()
    rememberLastAccount({ id: USER, email: 'a@example.org', name: 'Alice', language: 'fr' })
    await vi.waitFor(() => expect(rust.rows.get(`${META_VAULT}|accounts`)?.size).toBe(1))
    expect(rust.dump(META_VAULT)).not.toContain('a@example.org')
    await loadLastAccount()
    expect(readLastAccount()).toEqual({ id: USER, name: 'Alice', language: 'fr' })
  })
})
