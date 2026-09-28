/**
 * platform/work-offline — the installed app's bridge to its Rust side
 * (src-tauri/src/commands.rs). No `@tauri-apps/api` dependency: Tauri 2
 * injects `window.__TAURI_INTERNALS__.invoke`, which is all it wraps.
 * Every command is allowed by name in src-tauri/capabilities/default.json.
 */

export type Invoke = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>

interface TauriInternals {
  invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>
}

/** The installed app's `invoke`, or null in a browser. */
export function tauriInvoke(): Invoke | null {
  if (typeof window === 'undefined') return null
  const internals = (window as unknown as { __TAURI_INTERNALS__?: TauriInternals }).__TAURI_INTERNALS__
  if (!internals || typeof internals.invoke !== 'function') return null
  return <T>(cmd: string, args?: Record<string, unknown>) => internals.invoke(cmd, args) as Promise<T>
}

/**
 * The installed app's refresh token. Its pages live on another site
 * than the server, so the `SameSite=Strict` refresh cookie never
 * travels: the token goes in the refresh request body instead (the
 * server accepts both), and is kept in the OS keychain between starts.
 * In a browser these do nothing (the HttpOnly cookie does the job).
 */
export async function readInstalledRefreshToken(): Promise<string | null> {
  const invoke = tauriInvoke()
  if (!invoke) return null
  try {
    return (await invoke<string | null>('session_token_get')) ?? null
  } catch (err) {
    console.warn('[session] refresh token not read from the keychain', err)
    return null
  }
}

/** Keep (or, with null, forget) the installed app's refresh token. */
export async function storeInstalledRefreshToken(token: string | null): Promise<void> {
  const invoke = tauriInvoke()
  if (!invoke) return
  try {
    await invoke('session_token_set', { token })
  } catch (err) {
    // Not kept: the next start asks to sign in again.
    console.warn('[session] refresh token not kept in the keychain', err)
  }
}
