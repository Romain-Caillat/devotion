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
import { hydrateLiveBody, setLiveBodyUser } from '../liveBody'
import { migrateLocalStorage } from './migrate'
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
/** A paired wall is on screen: the account's vault and queues stay
 *  closed (the device owns the slot), the account asked for is
 *  remembered and opened once the wall goes. */
let held = false
let heldUser: string | null = null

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
  if (held) {
    heldUser = userId
    return Promise.resolve(null)
  }
  if (userId === activeUser) return whenVaultReady()
  activeUser = userId
  const mine = ++generation
  setKeptUser(null)
  setSaveQueueUser(null)
  setLiveBodyUser(null)
  setCurrentVault(null)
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
    setSaveQueueUser(userId)
    setLiveBodyUser(userId)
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

/**
 * A paired restricted device takes this tab (platform/work-offline,
 * wall screens): the account's vault and queues close, so nothing the
 * wall reads lands in an account's vault and no account queue replays
 * through the device. The account (the one open now, or the one asked
 * for meanwhile) comes back on `releaseAccountVault`.
 */
export function holdAccountVault(): void {
  if (held) return
  const was = activeUser
  void activateAccount(null)
  held = true
  heldUser = was
}

export function releaseAccountVault(open: Opener = openVault): Promise<Vault | null> {
  if (!held) return whenVaultReady()
  held = false
  const next = heldUser
  heldUser = null
  return activateAccount(next, open)
}

/** Test-only. */
export function resetVaultSessionForTests(): void {
  held = false
  heldUser = null
  activeUser = null
  generation++
  setVaultReady(Promise.resolve(null))
  setCurrentVault(null)
}
