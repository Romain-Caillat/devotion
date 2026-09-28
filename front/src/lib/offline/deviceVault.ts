/**
 * platform/work-offline, step 6 — wall screens (paired restricted
 * devices).
 *
 * A paired wall keeps its own vault, one per device
 * (`devotion-device-<deviceId>`, same backend and encryption as an
 * account's; its cache key in IndexedDB is accepted for kiosks), so it
 * keeps showing its dashboards and their data through a network cut.
 *
 * Rules, all enforced at this vault's door:
 * - It keeps only what belongs to the device's scope: its allowed
 *   dashboards and databases (as `/devices/me` lists them, already
 *   limited to what the owner can still read), and what sits under
 *   them. A read about anything else is not kept. That description is
 *   kept here too for an offline start; when the scope shrinks (checked
 *   at every heartbeat), what fell out is dropped at once.
 * - Never a ciphertext: the server already sends a wall the redacted
 *   shape of protected cells; a record holding an envelope is refused.
 * - No page bodies (a wall edits none). Policy "never stored" still
 *   wins (the account vault's chokepoint sits inside).
 * - Its outbox takes only what the device may do: a new entry
 *   (`create_entry`), cells (`update_entry`). Anything else is refused
 *   offline with a message; a server refusal (`READONLY_DEVICE`) becomes
 *   a kept version like any other.
 * - Revoked (the server refuses the device token): the whole vault
 *   goes, cache key included.
 *
 * While a wall is on screen it owns the tab's vault slot: the account
 * vault (an owner signed in on the same browser) is held closed, so a
 * wall read never lands in an account's vault and the other way round.
 */
import {
  ApiError,
  createEntry,
  type DeviceAction,
  type DeviceSelf,
  type EntryValues,
} from '../api'
import { i18n } from '@/i18n'
import { parseDashboardLayout, type Block } from '../types'
import { isEnvelope } from '../crypto/values'
import { hydrateKept, setKeptUser } from './kept'
import { enqueue, startOutbox, stopOutbox, uuidv7, type NewOutboxOp, type OutboxOp } from './outbox'
import {
  blocksIn,
  isNetworkFailure,
  lineageOf,
  noteBlocks,
  servingFromVault,
  type CachedBlock,
  type CachedQuery,
} from './readCache'
import {
  forgetAccountOnDevice,
  memoryVault,
  openVault,
  setDeviceSlot,
  type StoreName,
  type Vault,
} from './store'
import { holdAccountVault, releaseAccountVault } from './vaultSession'

type Opener = (key: string) => Promise<Vault>

/** The vault name of a device (`devotion-` + this). */
export function deviceVaultKey(deviceId: string): string {
  return `device-${deviceId}`
}

const SELF_ID = 'device:self'

interface Active {
  deviceId: string
  key: string
  ready: Promise<Vault | null>
  vault: Vault | null
}

let active: Active | null = null
let generation = 0
let self: DeviceSelf | null = null
/** Databases shown by the allowed dashboards' widgets. */
let sources = new Set<string>()

// ----- scope -----

function roots(): Set<string> | null {
  if (!self) return null
  // The server's list of databases wins; an older server gives none,
  // and the databases the dashboards' widgets show stand in.
  const databases = Array.isArray(self.databases) ? self.databases : [...sources]
  return new Set([...self.dashboards.map((d) => d.id), ...databases])
}

function inScope(id: string, allowed: Set<string> | null = roots()): boolean {
  if (!allowed) return false
  return lineageOf(id).some((x) => allowed.has(x))
}

function holdsCiphertext(value: unknown, depth = 0): boolean {
  if (depth > 64 || !value || typeof value !== 'object') return false
  if (isEnvelope(value)) return true
  for (const v of Object.values(value as Record<string, unknown>)) {
    if (holdsCiphertext(v, depth + 1)) return true
  }
  return false
}

const isDashboardId = (id: string) => !!self?.dashboards.some((d) => d.id === id)

function sourcesOf(block: Block): string[] {
  return parseDashboardLayout(block.properties ?? {})
    .map((w) => w.dataSourceId)
    .filter((s): s is string => typeof s === 'string')
}

/** Learn the databases an allowed dashboard shows. True when that
 *  changed what the device may keep. */
function learnSources(blocks: Block[]): boolean {
  let changed = false
  for (const b of blocks) {
    if (!isDashboardId(b.id)) continue
    for (const s of sourcesOf(b)) {
      if (!sources.has(s)) {
        sources.add(s)
        changed = true
      }
    }
  }
  return changed
}

function accepted(store: StoreName, id: string, value: unknown): boolean {
  if (store === 'live_docs') return false
  if (store !== 'blocks' && store !== 'queries') return true
  if (holdsCiphertext(value)) return false
  if (store === 'blocks') {
    const block = (value as Partial<CachedBlock> | null)?.block
    if (block) learnSources([block])
    return inScope(id)
  }
  const q = value as Partial<CachedQuery> | null
  learnSources(blocksIn(q?.data))
  const ids = Array.isArray(q?.blockIds) ? q.blockIds : []
  const allowed = roots()
  return ids.length > 0 && ids.every((b) => typeof b === 'string' && inScope(b, allowed))
}

/** The device's door: see the header. */
function withDeviceRules(inner: Vault): Vault {
  return {
    ...inner,
    put: async (store, id, value) => {
      if (!accepted(store, id, value)) return
      await inner.put(store, id, value)
    },
  }
}

/** Drop every read record that fell out of the scope. */
async function purgeOutOfScope(vault: Vault): Promise<void> {
  const blocks = await vault.list<CachedBlock>('blocks')
  const queries = await vault.list<CachedQuery>('queries')
  // Where each block sits, before judging it (after a restart nothing
  // was read yet this session).
  noteBlocks(blocks.map((b) => b.value.block).filter(Boolean))
  for (const q of queries) noteBlocks(blocksIn(q.value.data))
  const allowed = roots()
  for (const { id } of blocks) {
    if (!inScope(id, allowed)) await vault.delete('blocks', id)
  }
  for (const { id, value } of queries) {
    const ids = value.blockIds ?? []
    if (ids.length === 0 || !ids.every((b) => inScope(b, allowed))) await vault.delete('queries', id)
  }
}

/** Rebuild the widget sources from the dashboards this vault holds. */
async function rebuildSources(vault: Vault): Promise<void> {
  sources = new Set()
  for (const d of self?.dashboards ?? []) {
    const hit = await vault.get<CachedBlock>('blocks', d.id).catch(() => undefined)
    if (hit?.block) learnSources([hit.block])
  }
}

function validSelf(v: unknown): DeviceSelf | null {
  const o = v as Partial<DeviceSelf> | null
  if (!o || typeof o.id !== 'string' || typeof o.name !== 'string') return null
  if (!Array.isArray(o.allowedActions) || !Array.isArray(o.dashboards)) return null
  return o as DeviceSelf
}

// ----- lifecycle -----

/**
 * Open the vault of `deviceId` and give it this tab's slot. Resolves
 * with the vault once its kept versions and outbox are loaded. The same
 * device asked again gets the same activation.
 */
export function activateDevice(deviceId: string, open: Opener = openVault): Promise<Vault | null> {
  if (active?.deviceId === deviceId) return active.ready
  if (active) deactivateDevice({ release: false })
  holdAccountVault()
  const mine = ++generation
  const key = deviceVaultKey(deviceId)
  const state: Active = { deviceId, key, vault: null, ready: Promise.resolve(null) }
  state.ready = (async () => {
    let vault: Vault
    try {
      vault = withDeviceRules(await open(key))
    } catch (err) {
      console.warn('[offline] wall vault unavailable, keeping this visit in memory', err)
      vault = withDeviceRules(memoryVault())
    }
    if (mine !== generation) {
      ;(vault as { close?: () => void }).close?.()
      return null
    }
    self = validSelf(await vault.get('meta', SELF_ID).catch(() => undefined))
    await rebuildSources(vault)
    await hydrateKept(key, vault).catch((err: unknown) => console.error('[offline] wall kept versions not loaded', err))
    if (mine !== generation) return null
    setKeptUser(key)
    state.vault = vault
    await startOutbox(vault)
    return mine === generation ? vault : null
  })()
  active = state
  setDeviceSlot(state.ready)
  return state.ready
}

/** The wall left the screen: stop its outbox, close its vault, give
 *  the slot back to the account. */
export function deactivateDevice(opts: { release?: boolean } = {}): void {
  const was = active
  generation++
  active = null
  self = null
  sources = new Set()
  if (was) {
    stopOutbox()
    setKeptUser(null)
    ;(was.vault as { close?: () => void } | null)?.close?.()
  }
  setDeviceSlot(null)
  if (opts.release !== false) void releaseAccountVault()
}

/** Revoked: the whole vault of `deviceId` goes, cache key included,
 *  and nothing of it stays in memory. */
export async function forgetDeviceVault(deviceId: string): Promise<void> {
  const key = deviceVaultKey(deviceId)
  const was = active?.deviceId === deviceId ? active : null
  if (was) {
    generation++
    stopOutbox()
    setKeptUser(null)
    await hydrateKept(key, memoryVault()).catch(() => undefined)
    ;(was.vault as { close?: () => void } | null)?.close?.()
    active = null
    self = null
    sources = new Set()
    // The slot stays the device's (empty) until the wall leaves: the
    // account vault must not take over under the revoked screen.
    setDeviceSlot(Promise.resolve(null))
  }
  await forgetAccountOnDevice(key)
}

/** True while a paired wall is on screen in this tab. */
export function deviceWallActive(): boolean {
  return active !== null
}

// ----- the device's description -----

/** What the device knew of itself at its last check (kept for an
 *  offline start), or null. */
export function deviceSelf(): DeviceSelf | null {
  return self
}

/** The server described the device: keep it, and drop what fell out of
 *  its scope. */
export async function rememberDeviceSelf(next: DeviceSelf): Promise<void> {
  const state = active
  const vault = state ? await state.ready : null
  if (!state || state !== active || !vault) {
    self = next
    return
  }
  const before = JSON.stringify(self)
  self = next
  await vault.put('meta', SELF_ID, next).catch(() => undefined)
  if (before === JSON.stringify(next)) return
  await rebuildSources(vault)
  await purgeOutOfScope(vault).catch(() => undefined)
}

// ----- writes -----

const ACTION_OF: Partial<Record<NewOutboxOp['kind'], DeviceAction>> = {
  createEntry: 'create_entry',
  setCells: 'update_entry',
}

/** True when this device may queue a write of this kind. */
export function deviceMay(kind: NewOutboxOp['kind']): boolean {
  const action = ACTION_OF[kind]
  return !!action && !!self?.allowedActions.includes(action)
}

function refused(): ApiError {
  return new ApiError(
    i18n.t('errors:codes.DEVICE_OFFLINE_REFUSED'),
    'DEVICE_OFFLINE_REFUSED',
    undefined,
    403,
  )
}

/** Queue a write of the wall. Only what the device may do. */
export function enqueueForDevice(input: NewOutboxOp): Promise<OutboxOp> {
  if (!active || !deviceMay(input.kind)) return Promise.reject(refused())
  return enqueue(input)
}

/**
 * Add an entry from the wall: sent now when the server answers, queued
 * (with the same id, so a resend never duplicates it) when it does not.
 */
export async function deviceCreateEntry(
  collectionId: string,
  body: { title?: string; values?: EntryValues },
): Promise<'sent' | 'queued'> {
  const id = uuidv7()
  const queue = async () => {
    await enqueueForDevice({ kind: 'createEntry', parent: collectionId, target: id, ...body, label: body.title })
    return 'queued' as const
  }
  if (servingFromVault()) return queue()
  try {
    await createEntry(collectionId, { id, ...body })
    return 'sent'
  } catch (err) {
    if (!isNetworkFailure(err)) throw err
    return queue()
  }
}

/** Test-only. */
export function resetDeviceVaultForTests(): void {
  generation++
  active = null
  self = null
  sources = new Set()
}
