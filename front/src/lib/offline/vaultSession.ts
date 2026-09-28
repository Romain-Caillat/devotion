/**
 * platform/work-offline, step 2 — which vault this tab uses, and when.
 *
 * Signing in (or opening the last account offline) opens that account's
 * vault, moves the localStorage copies of step 1 into it once, loads the
 * three local queues from it (kept versions, titles and bodies, live
 * page bodies), and only then scopes them to the account, which replays
 * what waits. In that order: a replay against an empty queue would
 * write an empty copy back.
 */
import { hydrateKept, setKeptUser } from './kept'
import { hydrateSaveQueue, setSaveQueueUser } from '../saveQueue'
import { dropHeldCopies, hydrateLiveBody, setLiveBodyUser } from '../liveBody'
import { migrateLocalStorage } from './migrate'
import { startOutbox, stopOutbox } from './outbox'
import { knownPolicy, onPolicyChanged, registerPurgeHandler } from './policy'
import { purgeNeverStored, setExplicitPolicyLookup } from './readCache'
import {
  currentVault,
  memoryVault,
  openVault,
  setCurrentVault,
  setVaultReady,
  whenVaultReady,
  wipeOnSignOut,
  wipeReadCache,
  type Vault,
} from './store'

let activeUser: string | null = null
let generation = 0
const activatedListeners = new Set<(vault: Vault | null) => void>()

/** Called with the account's vault once its queues are live, and with
 *  null when the tab leaves that account (the catch-up starts and stops
 *  there). */
export function onVaultActivated(listener: (vault: Vault | null) => void): () => void {
  activatedListeners.add(listener)
  return () => activatedListeners.delete(listener)
}

function announce(vault: Vault | null) {
  activatedListeners.forEach((l) => {
    try {
      l(vault)
    } catch (err) {
      console.error('[offline] vault listener failed', err)
    }
  })
}

// One policy for the whole tab: the vault's chokepoint (through
// `readCache.storagePolicyOf`) sees a policy saved from the database
// menu at once, before any fresh copy of the database is read.
setExplicitPolicyLookup(knownPolicy)
onPolicyChanged((_id, next) => {
  if (next === 'never') void purgeNeverStored().catch(() => undefined)
})

// "Clear data kept on this device" (Settings): everything read for
// offline use goes, never what waits for the server.
registerPurgeHandler(async () => {
  const vault = currentVault()
  if (vault) await wipeReadCache(vault)
  dropHeldCopies()
})

type Opener = (userId: string) => Promise<Vault>

async function openOrFallBack(userId: string, open: Opener): Promise<Vault> {
  try {
    return await open(userId)
  } catch (err) {
    // IndexedDB refused (private window, blocked storage): the queues
    // still work for this visit, only surviving a restart is lost.
    console.warn('[offline] local vault unavailable, keeping this visit in memory', err)
    return memoryVault()
  }
}

/** Scope the local vault and queues to `userId` (null: nobody). */
export function activateAccount(userId: string | null, open: Opener = openVault): Promise<Vault | null> {
  if (userId === activeUser) return whenVaultReady()
  activeUser = userId
  const mine = ++generation
  stopOutbox()
  setKeptUser(null)
  setSaveQueueUser(null)
  setLiveBodyUser(null)
  setCurrentVault(null)
  announce(null)
  if (!userId) {
    setVaultReady(Promise.resolve(null))
    return whenVaultReady()
  }
  const ready = (async () => {
    const vault = await openOrFallBack(userId, open)
    if (mine !== generation) return null
    try {
      await migrateLocalStorage(userId, vault)
    } catch (err) {
      console.warn('[offline] localStorage copies not moved yet', err)
    }
    await Promise.all([
      hydrateKept(userId, vault),
      hydrateSaveQueue(userId, vault),
      hydrateLiveBody(userId, vault),
    ]).catch((err: unknown) => console.error('[offline] local queues not loaded', err))
    if (mine !== generation) return null
    setCurrentVault(vault)
    // Kept versions first: a replay refused for good lands there.
    setKeptUser(userId)
    // The outbox loads before the two queues replay: a title or body of
    // a page created offline must see that page's create still queued
    // (else its replay meets a 404 and is kept for nothing). And before
    // the vault is announced ready: a read answered from it right after
    // a reload already shows what still waits.
    try {
      await startOutbox(vault)
    } catch (err) {
      console.error('[offline] outbox not started', err)
    }
    if (mine !== generation) return null
    setSaveQueueUser(userId)
    setLiveBodyUser(userId)
    announce(vault)
    return vault
  })()
  setVaultReady(ready)
  return ready
}

async function vaultOf(userId: string, open: Opener): Promise<Vault | null> {
  if (userId === activeUser) return (await whenVaultReady()) ?? currentVault()
  try {
    return await open(userId)
  } catch {
    return null
  }
}

/** An explicit sign-out (owner decision "déconnexion"): what was read
 *  goes; what waits to be sent stays for this account's next sign-in. */
export async function wipeAfterSignOut(userId: string, open: Opener = openVault): Promise<void> {
  const vault = await vaultOf(userId, open)
  if (vault) await wipeOnSignOut(vault)
}

/** The session was refused (401 on refresh): not proof of revocation,
 *  so only the read cache goes. */
export async function wipeAfterRefusedSession(userId: string, open: Opener = openVault): Promise<void> {
  const vault = await vaultOf(userId, open)
  if (vault) await wipeReadCache(vault)
}

/** Test-only. */
export function resetVaultSessionForTests(): void {
  stopOutbox()
  activeUser = null
  generation++
  setVaultReady(Promise.resolve(null))
  setCurrentVault(null)
  activatedListeners.clear()
}
