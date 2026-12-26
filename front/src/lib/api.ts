import type {
  Aggregate,
  BehavioralTag,
  Block,
  Filter,
  Decorator,
  EffectiveRole,
  PermissionSubjectType,
  PermissionTuple,
  PropertyType,
  Relation,
  RollupConfig,
  SelectOption,
  SemanticTag,
  ViewConfig,
  ViewType,
  WidgetType,
} from './types'
import { i18n } from '@/i18n'
import { reportServerAnswer, reportServerUnreachable } from './offline/connectivity'
import { overlayPending, pendingBlock, queuedOps } from './offline/overlay'
import { currentVault, nextVaultReady } from './offline/store'
import {
  isNetworkFailure,
  isOfflineSession,
  keepAnswer,
  keptAnswer,
  keptBlock,
  markServedFromVault,
  noteBlocks,
  servingFromVault,
  storagePolicyOf,
  whenServingFromVault,
} from './offline/readCache'
import { apiUrl, requestCredentials } from './serverOrigin'
import { isInstalledApp } from './crypto/session'
import { readInstalledRefreshToken, storeInstalledRefreshToken } from './tauri'
import { graphqlClient, setDeviceMode as setGraphqlDeviceMode, setGuestToken } from './graphql'
import {
  BLOCK_QUERY,
  BLOCKS_BY_IDS_QUERY,
  COLLECTION_ENTRIES_QUERY,
  COLLECTION_TOTALS_QUERY,
  INCOMING_RELATIONS_QUERY,
  COLLECTION_VIEWS_QUERY,
  LINKED_VIEW_QUERY,
  EFFECTIVE_ROLE_ON_BLOCK_QUERY,
  FILTERED_COLLECTION_ENTRIES_QUERY,
  PERMISSIONS_BY_OBJECT_QUERY,
  SEARCH_COLLECTION_ENTRIES_QUERY,
  SHARE_TOKEN_CONTEXT_QUERY,
} from './queries'
import type { ShareLink, ShareTokenContext } from './types'


/**
 * Story 4.1 — auth bridge between `<AuthProvider>` and api.ts. The
 * provider calls `registerAuthBridge` on mount with three functions:
 *
 *   - `getAccessToken()` returns the current access token (or null).
 *   - `refresh()` performs one refresh round-trip and returns the new
 *     access token, `null` when the server refused it (a 401: the
 *     session is over), and throws when the server could not answer
 *     (network error, 502/503/504 while it restarts): the session is
 *     kept and the refresh retried.
 *   - `onUnauthenticated()` is called when refresh fails — the
 *     provider clears its state + redirects to /login.
 *
 * api.ts is provider-shape-agnostic; it only uses the three callbacks.
 */
interface AuthBridge {
  getAccessToken: () => string | null
  refresh: () => Promise<string | null>
  onUnauthenticated: () => void
}

let authBridge: AuthBridge | null = null

/**
 * Story 4.1 review patch [P1] — single-flight refresh promise. Without
 * this, N concurrent 401s (e.g. dashboard cold-load fires getPage +
 * listPageTree + listFilteredCollectionEntries simultaneously, all
 * with a stale access token) all call `bridge.refresh()` in parallel.
 * Single-use rotation means only the FIRST succeeds; the other N-1
 * fail with `INVALID_REFRESH_TOKEN` → `onUnauthenticated()` fires N-1
 * times → user is forced to /login despite the legitimate refresh
 * having succeeded. The single-flight memoised promise ensures every
 * concurrent caller awaits the same refresh round-trip.
 */
let inflightRefresh: Promise<RefreshOutcome> | null = null

/**
 * The single-flight promise is deliberately NOT reset here: a bridge
 * re-registered while a refresh is in flight would otherwise let the
 * next 401 start a second refresh on the same, about-to-be-rotated
 * cookie.
 */
export function registerAuthBridge(bridge: AuthBridge | null): void {
  authBridge = bridge
}

/** What a refresh came to: a new token, a refusal (signed out), or no
 *  answer from the server after the retries (still signed in). */
export type RefreshOutcome =
  | { kind: 'ok'; token: string }
  | { kind: 'refused' }
  | { kind: 'unavailable' }

/** Pauses between refresh attempts while the server does not answer
 *  (restart, deploy, offline). About 15 s in all before a request gives
 *  up; the session restore keeps trying past that. */
let refreshRetryDelaysMs = [500, 1000, 2000, 4000, 8000]
export function setRefreshRetryDelaysForTests(delays: number[]): void {
  refreshRetryDelaysMs = delays
}

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms))

/**
 * Tabs of one browser share the refresh cookie. Each refresh rotates it,
 * so two tabs refreshing at once would send the same token twice. The
 * Web Locks API serialises refreshes across every tab (and any duplicate
 * copy of this module); without it, the server's grace window for a
 * just-rotated token covers the race.
 */
const REFRESH_LOCK = 'devotion-auth-refresh'
function withRefreshLock<T>(fn: () => Promise<T>): Promise<T> {
  const locks = typeof navigator !== 'undefined' ? navigator.locks : undefined
  if (!locks?.request) return fn()
  return locks.request(REFRESH_LOCK, fn) as Promise<T>
}

/**
 * Refresh the session, sharing any refresh already in flight (refresh
 * tokens are single-use: two parallel refreshes would log the user
 * out). `staleToken` is the access token a caller saw refused: when the
 * current token already differs (another tab renewed it while this one
 * waited for the lock), that token is the answer and no refresh is sent.
 *
 * Only a refusal from the server ends the session. A refresh the server
 * could not answer is retried with backoff, then reported `unavailable`.
 */
export function refreshSession(staleToken?: string | null): Promise<RefreshOutcome> {
  if (!authBridge) return Promise.resolve({ kind: 'refused' })
  if (!inflightRefresh) {
    const bridge = authBridge
    inflightRefresh = withRefreshLock(() => runRefresh(bridge, staleToken)).finally(() => {
      inflightRefresh = null
    })
  }
  return inflightRefresh
}

async function runRefresh(
  bridge: AuthBridge,
  staleToken: string | null | undefined,
): Promise<RefreshOutcome> {
  const current = bridge.getAccessToken()
  if (staleToken !== undefined && current && current !== staleToken) {
    return { kind: 'ok', token: current }
  }
  for (let attempt = 0; ; attempt++) {
    try {
      const token = await bridge.refresh()
      return token ? { kind: 'ok', token } : { kind: 'refused' }
    } catch {
      if (attempt >= refreshRetryDelaysMs.length) return { kind: 'unavailable' }
      await sleep(refreshRetryDelaysMs[attempt])
    }
  }
}

/**
 * The session restore on page load: like `refreshSession`, but never
 * gives up while the server does not answer (a restart must not land
 * the user on the sign-in screen). Resolves once the server has said
 * yes or no.
 */
export async function restoreSessionUntilAnswered(): Promise<'ok' | 'refused'> {
  for (;;) {
    const outcome = await refreshSession()
    if (outcome.kind !== 'unavailable') return outcome.kind
    await sleep(refreshRetryDelaysMs[refreshRetryDelaysMs.length - 1] ?? 0)
  }
}

/** Stands in for a request whose session could not be renewed because
 *  the server did not answer: an outage, not a sign-out. */
function sessionUnavailableResponse(): Response {
  return new Response(
    JSON.stringify({
      error: { code: 'SESSION_UNAVAILABLE', message: 'The server is not answering. Retrying.' },
    }),
    { status: 503, headers: { 'Content-Type': 'application/json' } },
  )
}

/**
 * The one refresh-and-retry path for a request refused with 401 (REST
 * and GraphQL). `sentWith` is the access token the refused request
 * carried. In order:
 *   - the token changed since (another request or tab renewed it):
 *     retry with the current one, no refresh;
 *   - otherwise refresh (shared) and retry with the new token. A second
 *     refresh is allowed: another tab may rotate the cookie, revoking
 *     the token just obtained, between this refresh and its retry;
 *   - a refused refresh, or fresh tokens still refused, signs out;
 *   - a server that does not answer keeps the session and fails the
 *     request with a 503.
 */
async function retryAfter401(
  response: Response,
  sentWith: string | null,
  bridge: AuthBridge,
  send: (token: string) => Promise<Response>,
): Promise<Response> {
  let refreshes = 0
  for (let round = 0; round < 4 && response.status === 401; round++) {
    const current = bridge.getAccessToken()
    let next: string
    if (current && current !== sentWith) {
      next = current
    } else if (refreshes < 2) {
      refreshes += 1
      const outcome = await refreshSession(sentWith)
      if (outcome.kind === 'refused') {
        bridge.onUnauthenticated()
        return response
      }
      if (outcome.kind === 'unavailable') return sessionUnavailableResponse()
      next = outcome.token
    } else {
      break
    }
    sentWith = next
    response = await send(next)
  }
  if (response.status === 401) bridge.onUnauthenticated()
  return response
}

/**
 * Story 4.4 — register the current guest share token. Called by
 * `<GuestView>` on mount (and with `null` on unmount). Threads the
 * token to BOTH the REST `request<T>` helper (via `X-Share-Token`)
 * AND the urql GraphQL client (`setGuestToken`). `onInvalid` fires
 * when any guest request comes back as `INVALID_SHARE_TOKEN`
 * (expired / revoked mid-session) so `<GuestView>` can flip to the
 * expired state.
 */
let guestToken: string | null = null

/**
 * Session restore gate. `<AuthProvider>` opens it while it restores the
 * session on page load and closes it once that settles. Requests fired
 * meanwhile (the sidebar and views start fetching before the provider's
 * effect runs) wait for it instead of going out tokenless, collecting a
 * 401 each and racing refreshes of the same single-use cookie — the
 * loser of that race signs the user out. Without a provider (tests,
 * the guest surface before mount) the gate is open.
 */
let sessionRestore: Promise<void> | null = null
let endRestore: (() => void) | null = null
/** Idempotent while a restore is pending: StrictMode runs the provider's
 *  state initializer twice, and both calls must share one gate. */
export function beginSessionRestore(): () => void {
  if (!endRestore) {
    let resolve!: () => void
    sessionRestore = new Promise<void>((r) => {
      resolve = r
    })
    endRestore = () => {
      sessionRestore = null
      endRestore = null
      resolve()
    }
  }
  const end = endRestore
  return () => end()
}
export async function waitForSession(): Promise<void> {
  if (sessionRestore && !guestToken && !deviceMode) await sessionRestore
}

/**
 * access/register-devices — device mode. On a paired wall display the
 * credential is an HttpOnly cookie script cannot read; requests opt into
 * it with `X-Device: 1` and carry nothing else: never the user's Bearer
 * (a signed-in owner on the same browser must not turn the wall into
 * themselves), never a share token, and no refresh-and-retry on 401 (a
 * 401 here means the device was revoked). `onInvalid` fires on
 * `INVALID_DEVICE_TOKEN` so the wall can go blank.
 */
let deviceMode = false
let onDeviceTokenInvalid: (() => void) | null = null
export function setDeviceMode(on: boolean, onInvalid?: () => void): void {
  deviceMode = on
  onDeviceTokenInvalid = on ? (onInvalid ?? null) : null
  setGraphqlDeviceMode(on)
}
let onShareTokenInvalid: (() => void) | null = null
export function registerGuestToken(
  token: string | null,
  onInvalid?: () => void,
): void {
  guestToken = token
  onShareTokenInvalid = token ? (onInvalid ?? null) : null
  setGuestToken(token)
}

// ----------- Story 4.1 — auth-specific REST helpers ------------

export interface AuthUser {
  id: string
  email: string
  /** The name the household knows the person by; null for the original
   *  owner, created before names existed. */
  name?: string | null
  /** polish-errors-lang — the interface language the person chose on
   *  any device; null until they choose (the device decides). */
  language?: string | null
}

/** polish-errors-lang — remember the interface language on the
 *  signed-in account, so the next sign-in on any device uses it. */
export function setAccountLanguage(language: string): Promise<{ language: string }> {
  return request<{ language: string }>('/me/language', { method: 'PUT', body: { language } })
}

export interface LoginResponse {
  user: AuthUser
  access_token: string
  refresh_token: string
  access_expires_at: string
}

export async function refreshRequest(
  refreshTokenFallback?: string,
): Promise<LoginResponse> {
  // Browsers send the HttpOnly cookie automatically; native clients
  // pass the token via body fallback.
  // A refresh hanging on a half-dead server would hold the cross-tab
  // refresh lock: give up after 15 s, like any other outage.
  const signal =
    typeof AbortSignal !== 'undefined' && 'timeout' in AbortSignal
      ? AbortSignal.timeout(15_000)
      : undefined
  // platform/work-offline — the installed app keeps its token in the OS
  // keychain (its cookie never reaches the server) and must keep the
  // rotated one before anything else: the old one is spent.
  const installed = isInstalledApp()
  const token = refreshTokenFallback ?? (installed ? await readInstalledRefreshToken() : null)
  let res: LoginResponse
  try {
    res = await request<LoginResponse>('/auth/refresh', {
      method: 'POST',
      body: token ? { refresh_token: token } : undefined,
      signal,
    })
  } catch (err) {
    if (installed && (err as { status?: number } | null)?.status === 401) {
      await storeInstalledRefreshToken(null)
    }
    throw err
  }
  if (installed) await storeInstalledRefreshToken(res.refresh_token)
  return res
}

export async function logoutRequest(): Promise<void> {
  await request<void>('/auth/logout', { method: 'POST' })
}

// ----------- platform/deploy-self-hosted — first-start setup ------------

/** True on a fresh install: no account exists yet. `passkeys`: whether
 *  this server can use passkeys at all (its address is configured). */
export async function getSetupStatus(): Promise<{ needs_setup: boolean; passkeys?: boolean }> {
  return request<{ needs_setup: boolean; passkeys?: boolean }>('/setup')
}

/** A WebAuthn challenge from the server, answered under `ceremonyId`. */
export interface PasskeyChallenge {
  ceremonyId: string
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  options: Record<string, any>
}

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type PasskeyCredentialJson = Record<string, any>

/** Setup step 1: check the setup code, get the owner's passkey challenge. */
export async function beginSetupRequest(token: string, email: string): Promise<PasskeyChallenge> {
  return request<PasskeyChallenge>('/setup/options', {
    method: 'POST',
    body: { token, email },
  })
}

/** Setup step 2: create the owner with that passkey; signs this browser in. */
export async function finishSetupRequest(
  ceremonyId: string,
  credential: PasskeyCredentialJson,
): Promise<LoginResponse> {
  return request<LoginResponse>('/setup', {
    method: 'POST',
    body: { ceremonyId, credential },
  })
}

// ----------- access/sign-in-without-password ------------

export function passkeySignInOptions(): Promise<PasskeyChallenge> {
  return request<PasskeyChallenge>('/auth/passkey/options', { method: 'POST' })
}

export function passkeySignInRequest(
  ceremonyId: string,
  credential: PasskeyCredentialJson,
): Promise<LoginResponse> {
  return request<LoginResponse>('/auth/passkey', {
    method: 'POST',
    body: { ceremonyId, credential },
  })
}

/** access/sign-in-from-app — the passkey sign-in made in the system
 *  sheet for the installed app: a one-time code, bound to the app's
 *  challenge, instead of a session. */
export function appSignInRequest(
  ceremonyId: string,
  credential: PasskeyCredentialJson,
  challenge: string,
): Promise<{ code: string }> {
  return request<{ code: string }>('/auth/app-sign-in', {
    method: 'POST',
    body: { ceremonyId, credential, challenge },
  })
}

/** The installed app trades the sheet's code and its own secret for its
 *  session. */
export function appSignInExchange(code: string, verifier: string): Promise<LoginResponse> {
  return request<LoginResponse>('/auth/app-sign-in/exchange', {
    method: 'POST',
    body: { code, verifier },
  })
}

/** A recovery link opened: whose account, and the passkey challenge. */
export interface RecoveryStart extends PasskeyChallenge {
  email: string
}

/** Recovery step 1: check the link (not spent yet), get the challenge. */
export function beginRecoveryRequest(token: string): Promise<RecoveryStart> {
  return request<RecoveryStart>('/auth/recover/options', { method: 'POST', body: { token } })
}

/** Recovery step 2: spend the link, store the passkey, sign this browser in. */
export function finishRecoveryRequest(
  ceremonyId: string,
  credential: PasskeyCredentialJson,
): Promise<LoginResponse> {
  return request<LoginResponse>('/auth/recover', {
    method: 'POST',
    body: { ceremonyId, credential },
  })
}

export interface DeviceSignInRequest {
  /** Kept by this browser only; collects the answer. */
  secret: string
  /** The four-digit number to show; the approving device types it. */
  matchNumber: number
  expiresAt: string
}

/** A new device asks the account's trusted devices to let it in. */
export function createDeviceSignInRequest(email: string): Promise<DeviceSignInRequest> {
  return request<DeviceSignInRequest>('/auth/device-requests', {
    method: 'POST',
    body: { email },
    anonymous: true,
  })
}

export type DeviceSignInAnswer =
  | { status: 'pending' }
  | { status: 'closed' }
  | ({ status: 'approved' } & PairResult)

export function collectDeviceSignInRequest(secret: string): Promise<DeviceSignInAnswer> {
  return request<DeviceSignInAnswer>('/auth/device-requests/collect', {
    method: 'POST',
    body: { secret },
    anonymous: true,
  })
}

export interface Passkey {
  id: string
  name: string
  createdAt: string
  lastUsedAt: string | null
}

export interface StepUpProof {
  ceremonyId: string
  credential: PasskeyCredentialJson
}

export function listPasskeys(): Promise<Passkey[]> {
  return request<Passkey[]>('/passkeys')
}

/** A registration challenge; `stepUp` is required once a passkey exists. */
export function passkeyRegistrationOptions(stepUp?: StepUpProof): Promise<PasskeyChallenge> {
  return request<PasskeyChallenge>('/passkeys/options', {
    method: 'POST',
    body: stepUp ? { stepUp } : {},
  })
}

export function registerPasskey(
  ceremonyId: string,
  credential: PasskeyCredentialJson,
  name: string,
): Promise<Passkey> {
  return request<Passkey>('/passkeys', { method: 'POST', body: { ceremonyId, credential, name } })
}

export function renamePasskey(id: string, name: string): Promise<Passkey> {
  return request<Passkey>(`/passkeys/${id}`, { method: 'PATCH', body: { name } })
}

export function removePasskey(id: string): Promise<void> {
  return request<void>(`/passkeys/${id}`, { method: 'DELETE' })
}

/**
 * A fresh passkey check for one purpose. Approving a request takes the
 * number typed from the new device's screen: a wrong one is refused
 * (403 `WRONG_APPROVAL_NUMBER`, the last one `APPROVAL_NUMBER_EXHAUSTED`).
 */
export function stepUpOptions(
  ...args:
    | ['add_passkey']
    | ['manage_keys']
    | ['lower_protection']
    | ['approve', requestId: string, number: number]
    | ['approve_member', requestId: string, number: number]
): Promise<PasskeyChallenge> {
  const [purpose, requestId, number] = args
  return request<PasskeyChallenge>('/passkeys/step-up', {
    method: 'POST',
    body:
      purpose === 'add_passkey' || purpose === 'manage_keys' || purpose === 'lower_protection'
        ? { purpose }
        : { purpose, requestId, number },
  })
}

// ----------- access/enforce-encryption-tiers ------------

/** A wrapped copy of one of the user's level keys (ciphertext only). */
export interface KeyCopy {
  id: string
  level: 'secret' | 'yubikey'
  keyVersion: number
  keyId: string
  wrapper: 'passkey' | 'recovery'
  /** Passkey copies: the passkey it is bound to, and its credential id. */
  passkeyId?: string
  credentialId?: string
  passkeyName?: string
  authenticator?: 'platform' | 'security-key'
  alg: 'A256GCM'
  salt: string
  /** Recovery copies: Argon2id parameters. */
  kdf?: { alg: 'argon2id'; m: number; t: number; p: number }
  iv: string
  ct: string
  createdAt: string
}

export interface NewKeyCopy {
  level: 'secret' | 'yubikey'
  keyVersion: number
  keyId: string
  wrapper:
    | { kind: 'passkey'; authenticator: 'platform' | 'security-key' }
    | { kind: 'recovery'; kdf: { alg: 'argon2id'; m: number; t: number; p: number } }
  alg: 'A256GCM'
  salt: string
  iv: string
  ct: string
}

const KEY_COPIES_KEY = 'rest:keyCopies'

/**
 * platform/work-offline — the passkey copies are kept (ciphertext
 * sealed again under the vault's key) so a protected field can be
 * unlocked offline with a passkey or a YubiKey (owner decision "champ
 * Secret hors-ligne"). The paper card's copy never is: a copy of it on
 * a stolen device could be attacked at leisure.
 */
export async function listKeyCopies(): Promise<KeyCopy[]> {
  if (guestToken || deviceMode) return request<KeyCopy[]>('/keys')
  const fromVault = async () =>
    (await keptAnswer(KEY_COPIES_KEY, { mark: false }))?.data as KeyCopy[] | undefined
  if (servingFromVault()) {
    const hit = await fromVault()
    if (hit) return hit
    if (isOfflineSession()) throw offlineUnavailable()
  }
  try {
    const copies = await request<KeyCopy[]>('/keys')
    keepAnswer(KEY_COPIES_KEY, copies.filter((c) => c.wrapper === 'passkey'))
    return copies
  } catch (err) {
    if (!isNetworkFailure(err)) throw err
    const hit = await fromVault()
    if (hit) return hit
    throw err
  }
}

/**
 * One or two copies (one per level, each its own salt) under one
 * step-up, stored all or none. Every passkey copy is bound to the passkey
 * that signed `stepUp`; a card copy replaces the previous card.
 */
export function addKeyCopies(copies: NewKeyCopy[], stepUp: StepUpProof): Promise<KeyCopy[]> {
  return request<KeyCopy[]>('/keys', { method: 'POST', body: { copies, stepUp } })
}

/** 403 `LAST_KEY_COPY` for the last copy of a level's newest key. */
export function removeKeyCopy(id: string, stepUp: StepUpProof): Promise<void> {
  return request<void>(`/keys/${id}`, { method: 'DELETE', body: { stepUp } })
}

/** Raise (or lower) a column's protection. 403 `CLEAR_VALUES_REMAIN`
 *  while an entry still holds a clear value in it. Lowering (to
 *  ordinary, or YubiKey to Secret) takes `stepUp`, a fresh gesture for
 *  `stepUpOptions('lower_protection')` by an owner of the database
 *  (403 `STEP_UP_REQUIRED`, `PROTECTION_LOWER_OWNER_ONLY`, and
 *  `PROTECTION_LOWER_NEEDS_YUBIKEY` for a YubiKey column touched with
 *  anything else). */
export function setPropertyProtection(
  collectionId: string,
  name: string,
  level: 'secret' | 'yubikey' | null,
  stepUp?: StepUpProof,
): Promise<Block> {
  return request<Block>(`/blocks/${collectionId}/property-protection`, {
    method: 'PUT',
    body: stepUp ? { name, level, stepUp } : { name, level },
  })
}

/** platform/work-offline — what the database `collectionId` lets each
 *  device keep. Returns the updated collection. */
export function setOfflinePolicy(
  collectionId: string,
  offline: 'always' | 'visited' | 'never',
): Promise<Block> {
  return request<Block>(`/blocks/${collectionId}/offline`, { method: 'PUT', body: { offline } })
}

/** Upload a file encrypted on this device (`lib/crypto/files.ts`). */
export function uploadEncryptedFile(ciphertext: Uint8Array, encryption: object): Promise<FileMetadata> {
  const formData = new FormData()
  formData.append('encryption', JSON.stringify(encryption))
  formData.append('file', new Blob([new Uint8Array(ciphertext)], { type: 'application/octet-stream' }), 'protected.bin')
  return request<FileMetadata>('/files/upload', { method: 'POST', body: formData })
}

/**
 * access/enforce-encryption-tiers — may the readable file `fileId`,
 * attached in `pageId`'s body, be protected? Asked before the passkey
 * gesture and the upload. 400 `FILE_USED_ELSEWHERE` when it is attached
 * somewhere else too, `FILE_ALREADY_PROTECTED`; 404 when the page's
 * body does not hold it.
 */
export function checkFileProtection(pageId: string, fileId: string): Promise<{ allowed: true }> {
  return request<{ allowed: true }>(`/blocks/${pageId}/protect-file`, { method: 'POST', body: { fileId } })
}

/** Swap the readable `fileId` in `pageId`'s body for this device's
 *  encrypted upload of it; the server erases the readable copy
 *  everywhere. Returns the page. */
export function protectAttachedFile(pageId: string, fileId: string, protectedFileId: string): Promise<Block> {
  return request<Block>(`/blocks/${pageId}/protect-file`, {
    method: 'POST',
    body: { fileId, protectedFileId },
  })
}

/** Never carries the number: the approver types it from the new device. */
export interface PendingDeviceRequest {
  id: string
  /** "Safari on iPhone" — from the asking browser. */
  description: string
  createdAt: string
  expiresAt: string
}

export function listDeviceRequests(): Promise<PendingDeviceRequest[]> {
  return request<PendingDeviceRequest[]>('/devices/requests')
}

export function approveDeviceRequest(
  id: string,
  body: { stepUp: StepUpProof } & NewDeviceInput,
): Promise<void> {
  return request<void>(`/devices/requests/${id}/approve`, { method: 'POST', body: { ...body } })
}

export function denyDeviceRequest(id: string): Promise<void> {
  return request<void>(`/devices/requests/${id}/deny`, { method: 'POST' })
}

// ----------- access/manage-household ------------

/** An invitation link opened: who is invited, and the passkey challenge. */
export interface JoinStart extends PasskeyChallenge {
  name: string
  email: string
}

/** Join step 1: check the invitation code (not spent yet). Anonymous: a
 *  bad code is 401 `INVALID_INVITATION`, never a reason to refresh. */
export function beginJoinRequest(code: string): Promise<JoinStart> {
  return request<JoinStart>('/auth/join/options', { method: 'POST', body: { code }, anonymous: true })
}

export interface JoinRequest {
  /** Kept by this browser only; collects the answer. */
  secret: string
  /** The four-digit number to show; the administrator types it. */
  matchNumber: number
  expiresAt: string
}

/** Join step 2: spend the code, store the passkey, ask to be let in. */
export function finishJoinRequest(
  ceremonyId: string,
  credential: PasskeyCredentialJson,
): Promise<JoinRequest> {
  return request<JoinRequest>('/auth/join', {
    method: 'POST',
    body: { ceremonyId, credential },
    anonymous: true,
  })
}

export type JoinAnswer =
  | { status: 'pending' }
  | { status: 'closed' }
  | ({ status: 'approved'; kind: 'trusted' } & LoginResponse)

export function collectJoinRequest(secret: string): Promise<JoinAnswer> {
  return request<JoinAnswer>('/auth/join/collect', { method: 'POST', body: { secret }, anonymous: true })
}

/** A person of the household: one account (not the older "household"
 *  group, which leaves out the original owner). */
export interface HouseholdAccount {
  id: string
  /** Null for the original owner, created before names existed. */
  name: string | null
  email: string
  isAdmin: boolean
  joinedAt: string
}

export type InvitationState = 'invited' | 'code_expired' | 'requested' | 'request_expired'

/** Never carries the code nor the number. */
export interface HouseholdInvitation {
  id: string
  name: string
  email: string
  state: InvitationState
  createdAt: string
  codeExpiresAt: string
  /** "Safari on iPhone" — once the person has asked to join. */
  description?: string
  requestedAt?: string
  requestExpiresAt?: string
}

export function listHouseholdAccounts(): Promise<HouseholdAccount[]> {
  return request<HouseholdAccount[]>('/household/members')
}

export function removeHouseholdAccount(userId: string): Promise<void> {
  return request<void>(`/household/members/${userId}`, { method: 'DELETE' })
}

export function listHouseholdInvitations(): Promise<HouseholdInvitation[]> {
  return request<HouseholdInvitation[]>('/household/invitations')
}

/** `joinUrl` is shown once: valid 7 days, single use. */
export function inviteHouseholdMember(
  name: string,
  email: string,
): Promise<{ invitation: HouseholdInvitation; joinUrl: string }> {
  return request<{ invitation: HouseholdInvitation; joinUrl: string }>('/household/invitations', {
    method: 'POST',
    body: { name, email },
  })
}

export function withdrawHouseholdInvitation(id: string): Promise<void> {
  return request<void>(`/household/invitations/${id}`, { method: 'DELETE' })
}

export function approveHouseholdInvitation(id: string, stepUp: StepUpProof): Promise<HouseholdAccount> {
  return request<HouseholdAccount>(`/household/invitations/${id}/approve`, {
    method: 'POST',
    body: { stepUp },
  })
}

export function denyHouseholdInvitation(id: string): Promise<void> {
  return request<void>(`/household/invitations/${id}/deny`, { method: 'POST' })
}

/**
 * Structured error thrown by every REST + GraphQL client call.
 * Carries the backend's error `code` (and optional `orphanProperty`
 * extracted by `error.rs::classify_validation`) so consumers can
 * pattern-match on the code instead of fragile substring-on-message.
 */
export class ApiError extends Error {
  readonly code: string
  readonly orphanProperty?: string
  /** HTTP status, when the server answered at all. */
  readonly status?: number
  /** access/rate-limit-sign-in — seconds to wait after a 429. */
  readonly retryAfterSeconds?: number
  /** polish-errors-lang — the values the code's text needs (a column
   *  name, a limit), from `details.params` / the `params` extension. */
  readonly params?: Record<string, unknown>

  constructor(
    message: string,
    code = 'UNKNOWN_ERROR',
    orphanProperty?: string,
    status?: number,
    retryAfterSeconds?: number,
    params?: Record<string, unknown>,
  ) {
    super(message)
    this.name = 'ApiError'
    this.code = code
    this.orphanProperty = orphanProperty
    this.status = status
    this.retryAfterSeconds = retryAfterSeconds
    this.params = params
  }
}

/**
 * access/rate-limit-sign-in — the readable message for a refused
 * attempt (429: too many failed tries at a password or a code), or
 * null when `err` is something else.
 */
export function tooManyAttemptsMessage(err: unknown): string | null {
  if (!(err instanceof ApiError) || (err.status !== 429 && err.code !== 'TOO_MANY_ATTEMPTS')) {
    return null
  }
  // platform/translate-the-interface — the reference plural example:
  // `seconds` / `minutes` carry `_one` / `_other` (and `_many` in French).
  const secs = err.retryAfterSeconds
  let wait = i18n.t('errors:throttle.fewMinutes')
  if (secs !== undefined && secs > 0) {
    wait =
      secs < 60
        ? i18n.t('errors:throttle.seconds', { count: secs })
        : i18n.t('errors:throttle.minutes', { count: Math.ceil(secs / 60) })
  }
  return i18n.t('errors:throttle.message', { wait })
}

/** Seconds from the body (`details.retryAfterSeconds`), else the header. */
function retryAfterOf(response: Response, json: unknown): number | undefined {
  const fromBody = (json as { error?: { details?: { retryAfterSeconds?: unknown } } } | null)?.error
    ?.details?.retryAfterSeconds
  if (typeof fromBody === 'number' && Number.isFinite(fromBody)) return fromBody
  const header = Number(response.headers.get('retry-after'))
  return Number.isFinite(header) && header > 0 ? header : undefined
}

/**
 * Extract the `{ code, orphanProperty }` extension pair from a urql
 * error. urql v5 exposes the GraphQL error list as `graphQLErrors`.
 */
function graphqlErrorDetails(err: {
  graphQLErrors?: ReadonlyArray<{
    extensions?: Record<string, unknown>
    message: string
  }>
  message: string
}): { code: string; message: string; orphanProperty?: string; params?: Record<string, unknown> } {
  const first = err.graphQLErrors?.[0]
  const ext = first?.extensions ?? {}
  const code = typeof ext.code === 'string' ? ext.code : 'UNKNOWN_ERROR'
  const orphanProperty =
    typeof ext.orphanProperty === 'string' ? ext.orphanProperty : undefined
  const message = first?.message ?? err.message
  return { code, message, orphanProperty, params: paramsOf(ext.params) }
}

/** The `ApiError` for a failed GraphQL call. */
export function graphqlApiError(err: Parameters<typeof graphqlErrorDetails>[0]): ApiError {
  const d = graphqlErrorDetails(err)
  return new ApiError(d.message, d.code, d.orphanProperty, undefined, undefined, d.params)
}

function paramsOf(raw: unknown): Record<string, unknown> | undefined {
  return raw && typeof raw === 'object' && !Array.isArray(raw)
    ? (raw as Record<string, unknown>)
    : undefined
}

export interface RequestOptions extends Omit<RequestInit, 'body'> {
  /**
   * Body to send. Plain objects / arrays are JSON.stringified automatically
   * and `Content-Type: application/json` is added. Pass a `FormData` or
   * `Blob` instance to send a multipart / binary body (the browser sets
   * the appropriate Content-Type with boundary).
   */
  body?: BodyInit | Record<string, unknown> | unknown[] | null
  /** Send no credential at all (pairing a device: the code is the
   *  grant, and a stale access token would only get it refused). */
  anonymous?: boolean
}

/**
 * Canonical wrapper around fetch for the Devotion REST API.
 *
 * Behaviors:
 *   - Prepends `/api` to the url
 *   - Adds `Content-Type: application/json` ONLY when the body is a plain
 *     object/array (so FormData uploads work correctly)
 *   - Unwraps the `{data: ...}` envelope on success and returns `data` typed
 *     as `T`
 *   - Throws an `Error` with the server's `error.message` on non-2xx
 *   - Returns `undefined as T` for 204 No Content responses
 */
/**
 * True for any value `fetch` can accept directly as a body — the browser
 * will set its own Content-Type (with multipart boundary, binary
 * encoding, etc.). Anything else is treated as a plain JSON payload and
 * gets `JSON.stringify` + `application/json` applied.
 */
function isNativeFetchBody(body: unknown): body is BodyInit {
  return (
    body instanceof FormData ||
    body instanceof Blob ||
    body instanceof ArrayBuffer ||
    body instanceof URLSearchParams ||
    typeof body === 'string'
  )
}

/**
 * Story 4.1 — internal helper. Builds the headers / body and runs
 * `fetch`, attaching the access token from the auth bridge if present.
 * The `request<T>` wrapper above adds the 401-retry-once layer.
 */
async function rawFetch(
  url: string,
  options: RequestOptions,
  accessTokenOverride?: string | null,
): Promise<Response> {
  const { body: rawBody, headers: rawHeaders, anonymous, ...rest } = options
  const headers = new Headers(rawHeaders)
  let body: BodyInit | null | undefined

  if (rawBody == null) {
    body = rawBody as null | undefined
  } else if (isNativeFetchBody(rawBody)) {
    body = rawBody
  } else {
    body = JSON.stringify(rawBody)
    if (!headers.has('Content-Type')) {
      headers.set('Content-Type', 'application/json')
    }
  }
  if (anonymous) {
    return fetch(apiUrl(url), { credentials: requestCredentials(), ...rest, headers, body })
  }
  if (deviceMode) {
    headers.set('X-Device', '1')
    return fetch(apiUrl(url), {
      credentials: requestCredentials(),
      ...rest,
      headers,
      body,
    })
  }
  const accessToken =
    accessTokenOverride !== undefined
      ? accessTokenOverride
      : (authBridge?.getAccessToken() ?? null)
  if (accessToken && !headers.has('Authorization')) {
    headers.set('Authorization', `Bearer ${accessToken}`)
  }
  // Story 4.4 — guest surface: no user access token, but a share
  // token is registered. Bearer-User still wins server-side if both
  // somehow present (the middleware checks Bearer first).
  if (!accessToken && guestToken && !headers.has('X-Share-Token')) {
    headers.set('X-Share-Token', guestToken)
  }

  // `credentials: 'include'` lets the HttpOnly refresh cookie ride
  // along on /api/auth/refresh; safe on same-origin REST otherwise.
  return fetch(apiUrl(url), {
    credentials: requestCredentials(),
    ...rest,
    headers,
    body,
  })
}

/**
 * The current in-memory access token, for the two WebSocket routes
 * (live editing, realtime) whose browser API cannot send headers: they
 * pass it as `?access_token=` on the upgrade request.
 */
export function currentAccessToken(): string | null {
  return authBridge?.getAccessToken() ?? null
}

/**
 * Refresh the access token through the shared `refreshSession`. `null`
 * when it was refused or the server did not answer.
 */
export async function refreshAccessToken(): Promise<string | null> {
  const outcome = await refreshSession()
  return outcome.kind === 'ok' ? outcome.token : null
}

/**
 * `fetch` for the GraphQL HTTP client, with the same one-shot
 * refresh-on-401 as `request`: an access token that expired while the
 * machine slept (the 10-minute renewal timer does not fire during
 * sleep) is renewed once through the shared single-flight refresh, and
 * the request retried with the new token. A failed refresh, or a retry
 * still refused, signs out like the REST path does.
 */
export async function fetchWithRefreshOn401(
  input: RequestInfo | URL,
  init?: RequestInit,
): Promise<Response> {
  await waitForSession()
  // Headers were built before the wait: attach the token restored since.
  const initHeaders = new Headers(init?.headers)
  const restored = authBridge?.getAccessToken()
  if (restored && !initHeaders.has('Authorization')) {
    initHeaders.set('Authorization', `Bearer ${restored}`)
    init = { ...init, headers: initHeaders }
  }
  const sentWith = new Headers(init?.headers).get('Authorization')?.replace(/^Bearer /, '') ?? null
  const response = await fetch(input, init)
  if (response.status !== 401 || !authBridge) return response
  return retryAfter401(response, sentWith, authBridge, (token) => {
    const headers = new Headers(init?.headers)
    headers.set('Authorization', `Bearer ${token}`)
    return fetch(input, { ...init, headers })
  })
}

/**
 * platform/work-offline — `fetch` for the GraphQL HTTP client on a
 * paired wall: reports whether the server answers (the wall then reads
 * its vault), and a refused device token goes blank at once instead of
 * waiting for the next heartbeat.
 */
export async function deviceGraphqlFetch(
  input: RequestInfo | URL,
  init?: RequestInit,
): Promise<Response> {
  let response: Response
  try {
    response = await fetch(input, init)
  } catch (err) {
    if (!(err instanceof DOMException && err.name === 'AbortError')) reportServerUnreachable()
    throw err
  }
  reportServerAnswer(response.status)
  if (response.status === 401 && deviceMode) {
    const code = await response
      .clone()
      .json()
      .then((j: { error?: { code?: unknown } } | null) => j?.error?.code)
      .catch(() => undefined)
    if (code === 'INVALID_DEVICE_TOKEN') onDeviceTokenInvalid?.()
  }
  return response
}

/** `rawFetch` plus the one-shot refresh-and-retry on 401 (see below). */
/** platform/work-offline — every answer (or its absence) tells the
 *  offline banner whether the server can be reached. */
async function reportingFetch(
  url: string,
  options: RequestOptions,
  accessTokenOverride?: string | null,
): Promise<Response> {
  let response: Response
  try {
    response = await rawFetch(url, options, accessTokenOverride)
  } catch (err) {
    if (!(err instanceof DOMException && err.name === 'AbortError')) reportServerUnreachable()
    throw err
  }
  reportServerAnswer(response.status)
  return response
}

async function fetchWithRefresh(url: string, options: RequestOptions): Promise<Response> {
  if (!url.startsWith('/auth/')) await waitForSession()
  const sentWith = authBridge?.getAccessToken() ?? null
  const response = await reportingFetch(url, options)

  // Story 4.1 — transparent refresh on 401 (`retryAfter401`). Auth
  // endpoints themselves bypass it to avoid recursion.
  // Pairing is a sign-in of its own: a refused code is not an expired
  // session, and a device has no session to refresh.
  // First-run setup has no session either: its 401 (a refused passkey)
  // is an answer, not an expiry.
  const isAuthEndpoint =
    url.startsWith('/auth/') || url === '/devices/pair' || url === '/setup' || url === '/setup/options'
  if (response.status === 401 && !isAuthEndpoint && !deviceMode && authBridge) {
    return retryAfter401(response, sentWith, authBridge, (token) => reportingFetch(url, options, token))
  }
  return response
}

async function request<T>(url: string, options: RequestOptions = {}): Promise<T> {
  const json = await requestJson(url, options)
  return (json?.data ?? (json as unknown)) as T
}

/**
 * A JSON route's `data`, with the same session handling and errors as
 * every call in this file. For feature libraries (`lib/llm.ts`) that
 * keep their routes next to their own types.
 */
export function apiRequest<T>(url: string, options: RequestOptions = {}): Promise<T> {
  return request<T>(url, options)
}

/**
 * intelligence/configure-models — a streamed answer (server-sent
 * events). Same session handling as `request` (one refresh and retry on
 * 401); a refusal before the stream starts throws the usual `ApiError`.
 * The caller reads `response.body`.
 */
export async function apiStream(url: string, options: RequestOptions = {}): Promise<Response> {
  const headers = new Headers(options.headers)
  headers.set('Accept', 'text/event-stream')
  const response = await fetchWithRefresh(url, { ...options, headers })
  if (response.ok) return response
  const json = await response.json().catch(() => null)
  throw new ApiError(
    json?.error?.message ?? `Request failed (${response.status})`,
    typeof json?.error?.code === 'string' ? json.error.code : 'UNKNOWN_ERROR',
    undefined,
    response.status,
    retryAfterOf(response, json),
    paramsOf(json?.error?.details?.params),
  )
}

/**
 * platform/adapt-mobile-layout — one page of a list route. List routes
 * take `?cursor=&limit=` and answer `{ data: [...], nextCursor }`;
 * `nextCursor` is null (or absent) on the last page.
 */
export interface ListPage<T> {
  items: T[]
  nextCursor: string | null
}

function withQuery(url: string, params: Record<string, string | number | undefined>): string {
  const qs = new URLSearchParams()
  for (const [key, value] of Object.entries(params)) {
    if (value !== undefined && value !== '') qs.set(key, String(value))
  }
  const str = qs.toString()
  if (!str) return url
  return `${url}${url.includes('?') ? '&' : '?'}${str}`
}

async function requestPage<T>(url: string): Promise<ListPage<T>> {
  const json = await requestJson(url, {})
  const items = Array.isArray(json?.data) ? (json.data as T[]) : []
  const next = typeof json?.nextCursor === 'string' ? json.nextCursor : null
  return { items, nextCursor: next }
}

/**
 * Every item of a list route, following its cursors. `onPage` sees the
 * items gathered so far after each page but the last, so a caller can
 * draw the first page while the rest arrives.
 */
async function requestAllPages<T>(
  url: string,
  onPage?: (soFar: T[]) => void,
): Promise<T[]> {
  const all: T[] = []
  let cursor: string | undefined
  for (;;) {
    const page = await requestPage<T>(withQuery(url, { cursor }))
    all.push(...page.items)
    // A cursor that does not move would loop forever; stop instead.
    if (!page.nextCursor || page.nextCursor === cursor) return all
    cursor = page.nextCursor
    onPage?.([...all])
  }
}

// eslint-disable-next-line @typescript-eslint/no-explicit-any
async function requestJson(url: string, options: RequestOptions = {}): Promise<any> {
  const response = await fetchWithRefresh(url, options)

  if (response.status === 204) {
    return undefined
  }

  // Validate Content-Type before parsing: if the server returned HTML
  // (proxy error page, captive portal, reverse-proxy 502) we want to
  // surface the raw body in the thrown error rather than silently turn
  // `json` into null and claim the request "succeeded with no data".
  // Reproduces the urql v5 bug pattern where a non-JSON 200 was treated
  // as an empty success.
  const contentType = response.headers.get('content-type') ?? ''
  const isJson = contentType.includes('application/json')

  if (!isJson) {
    const text = await response.text().catch(() => '')
    if (!response.ok) {
      throw new ApiError(
        `Request failed (${response.status})${text ? `: ${text.slice(0, 200)}` : ''}`,
        // A body over the route's size limit is refused before any
        // handler runs, in plain text: name it so the screen can say so.
        response.status === 413 ? 'PAYLOAD_TOO_LARGE' : 'HTTP_ERROR',
        undefined,
        response.status,
        retryAfterOf(response, null),
      )
    }
    throw new ApiError(
      `Unexpected non-JSON response (${response.status}, ${contentType || 'no content-type'})`,
      'HTTP_ERROR',
    )
  }

  const json = await response.json().catch(() => null)
  if (!response.ok) {
    const message = json?.error?.message ?? `Request failed (${response.status})`
    const code = typeof json?.error?.code === 'string' ? json.error.code : 'UNKNOWN_ERROR'
    const orphan =
      typeof json?.error?.details?.orphanProperty === 'string'
        ? json.error.details.orphanProperty
        : undefined
    // Story 4.4 — a guest's token expired / was revoked mid-session.
    // Signal `<GuestView>` so it can flip to the expired surface.
    if (code === 'INVALID_SHARE_TOKEN') {
      onShareTokenInvalid?.()
    }
    if (code === 'INVALID_DEVICE_TOKEN' && deviceMode) {
      onDeviceTokenInvalid?.()
    }
    throw new ApiError(
      message,
      code,
      orphan,
      response.status,
      retryAfterOf(response, json),
      paramsOf(json?.error?.details?.params),
    )
  }
  return json
}

export function createPage(opts: { id?: string; parentId?: string } = {}): Promise<Block> {
  // platform/work-offline — `id` (client-chosen, idempotent replay) and
  // `parentId` go in a body only when given: a plain create stays a
  // bare POST.
  const body: Record<string, string> = {}
  if (opts.id) body.id = opts.id
  if (opts.parentId) body.parentId = opts.parentId
  return request<Block>('/blocks/pages', {
    method: 'POST',
    ...(Object.keys(body).length > 0 ? { body } : {}),
  })
}

/**
 * `databases/nest-in-pages` — `parentId` nests the new database under
 * that page from the start (no create-then-move, so permission
 * inheritance comes for free server-side). Omitted, the request stays
 * byte-identical to the pre-ticket bare POST that creates a root-level
 * database.
 *
 * The body MUST be handed over as a plain object, not a pre-stringified
 * JSON string: `rawFetch` treats any string as a native fetch body and
 * deliberately leaves `Content-Type` alone for it, so the browser stamps
 * `text/plain` and axum's `Option<Json<..>>` extractor rejects the
 * request with 415 before the handler ever runs.
 */
export function createDatabase(parentId?: string): Promise<Block> {
  return request<Block>('/blocks/collections', {
    method: 'POST',
    ...(parentId ? { body: { parentId } } : {}),
  })
}

/**
 * Story 3.1 — create a new top-level dashboard block. Mirrors
 * `createDatabase`'s shape (POST with no body); the backend
 * `block_service::create_dashboard` seeds `properties.title` and
 * `properties.layout = []`.
 */
export function createDashboard(): Promise<Block> {
  return request<Block>('/blocks/dashboards', { method: 'POST' })
}

/**
 * Story 3.2 — append a widget to a dashboard's `properties.layout`.
 * The backend mints the entry id server-side (per AC2) and gives it the
 * first free spot, or `spot` as it is (Undo). Returns the full updated dashboard
 * `Block`; callers diff `properties.layout` to find the new entry.
 *
 * Wire shape: `{ type, dataSourceId? }`. The `dataSourceId` field is
 * REQUIRED for `list` / `metrics` / `calendar` and FORBIDDEN for
 * `text` (validated server-side; specific error codes returned).
 */
export function addWidget(
  dashboardId: string,
  body: {
    type: WidgetType
    dataSourceId: string | null
    /**
     * Story 3.4 review patch P8 — accept an optional `config`
     * alongside the type + source so the WidgetFrame undo flow can
     * preserve the user's per-type customisations (markdown,
     * aggregate, dateProperty) instead of resetting to the per-type
     * default. When omitted, the server falls back to
     * `default_config_for(type)`.
     */
    config?: Record<string, unknown>
    spot?: { x: number; y: number; w: number; h: number }
  },
): Promise<Block> {
  return request<Block>(`/blocks/${dashboardId}/widgets`, {
    method: 'POST',
    body,
  })
}

/**
 * Story 3.2 + 3.3 — patch one widget's `dataSourceId` and/or `config`.
 * The widget's `type` is taken from the existing entry server-side
 * (re-typing is destroy-and-recreate per AC3.2 — the body has no
 * `type` field).
 *
 * `dataSourceId` MAY be `null` only on Text widgets (FORBIDDEN code on
 * non-text); MAY be a UUID string for List / Metrics / Calendar.
 * `config` is optional — when present, validated against the per-type
 * schema (Story 3.3 AC2). Both keys are independently optional, so
 * a body with neither field still hits the server (which validates
 * dashboard type + widget id existence).
 */
export function patchWidget(
  dashboardId: string,
  widgetId: string,
  body: { dataSourceId?: string | null; config?: Record<string, unknown> },
): Promise<Block> {
  return request<Block>(`/blocks/${dashboardId}/widgets/${widgetId}`, {
    method: 'PATCH',
    body,
  })
}

/**
 * Story 3.2 — remove a widget. Returns nothing (204). On a stale id
 * the server returns `VALIDATION_ERROR_WIDGET_NOT_FOUND`; the caller
 * (`DashboardView`) maps that to a "Widget already removed" toast +
 * dashboard refetch (AC6.4).
 */
export function removeWidget(
  dashboardId: string,
  widgetId: string,
): Promise<void> {
  return request<void>(`/blocks/${dashboardId}/widgets/${widgetId}`, {
    method: 'DELETE',
  })
}

/**
 * Story 3.4 — bulk update widget geometry.
 *
 * Body shape: `{ widgets: [{ id, x, y, w, h }, ...] }` (camelCase wire,
 * deny-unknown-fields per-entry server-side). Returns the full updated
 * dashboard `Block`.
 *
 * Geometry-only — `dataSourceId` and `config` go through `patchWidget`.
 * The server validates each entry against the same rules
 * `validate_layout_value` enforces (1×1 to 4×4 caps, in-grid bounds,
 * id existence on the dashboard). A stale widget id surfaces as
 * `VALIDATION_ERROR_WIDGET_NOT_FOUND`; the caller (`DashboardView`)
 * maps that to a "removed by another tab" toast + dashboard refetch
 * (Story 3.4 AC8.1).
 */
export function patchLayout(
  dashboardId: string,
  widgets: ReadonlyArray<{ id: string; x: number; y: number; w: number; h: number }>,
): Promise<Block> {
  return request<Block>(`/blocks/${dashboardId}/layout`, {
    method: 'PATCH',
    body: { widgets },
  })
}

export interface PropertyTagOptions {
  semanticTags?: SemanticTag[]
  decorators?: Decorator[]
  behavioralTags?: BehavioralTag[]
  /**
   * Story 2.10 — Relation property target collection id. REQUIRED on
   * `relation` properties; MUST be omitted on every other type. The
   * backend's `validate_new_property` enforces both rules.
   */
  targetCollectionId?: string
  /** compute-columns — REQUIRED on `formula` properties, omitted elsewhere. */
  formula?: string
  /** compute-columns — REQUIRED on `rollup` properties, omitted elsewhere. */
  rollup?: RollupConfig
}

export function addProperty(
  collectionId: string,
  name: string,
  type: PropertyType,
  options?: PropertyTagOptions,
): Promise<Block> {
  // Omit empty tag arrays so the wire payload stays bit-identical to
  // Story 2.1 when no tags are provided — backend `skip_serializing_if`
  // mirrors this behavior, and existing tests assert the minimal shape.
  const body: Record<string, unknown> = { name, type }
  if (options?.semanticTags?.length) body.semanticTags = options.semanticTags
  if (options?.decorators?.length) body.decorators = options.decorators
  if (options?.behavioralTags?.length) body.behavioralTags = options.behavioralTags
  // Story 2.10 — Only include the target id when set. The backend
  // expects camelCase wire (`targetCollectionId`).
  if (options?.targetCollectionId) {
    body.targetCollectionId = options.targetCollectionId
  }
  if (options?.formula !== undefined) body.formula = options.formula
  if (options?.rollup) body.rollup = options.rollup

  return request<Block>(`/blocks/${collectionId}/properties`, {
    method: 'POST',
    body,
  })
}

export function updatePropertyTags(
  collectionId: string,
  name: string,
  tags: {
    semanticTags: SemanticTag[]
    decorators: Decorator[]
    behavioralTags: BehavioralTag[]
  },
): Promise<Block> {
  return request<Block>(`/blocks/${collectionId}/properties`, {
    method: 'PATCH',
    body: { name, ...tags },
  })
}

/** platform/work-offline — what a screen gets for something never read
 *  on this device while the server cannot be reached. */
export function offlineUnavailable(): ApiError {
  return new ApiError('Not available offline on this device', 'OFFLINE_UNAVAILABLE')
}

/**
 * A block for a screen. platform/work-offline — kept for offline reading
 * once read; answered from the account's vault while the server cannot
 * be reached (the screen then marks it "version du …").
 */
export async function getPage(id: string): Promise<Block> {
  // A guest keeps nothing on the device. A paired wall does, in its own
  // vault (lib/offline/deviceVault.ts).
  if (guestToken) return fetchPage(id)
  // platform/work-offline — from the vault, with this device's queued
  // writes on top; a page created offline exists only in the outbox.
  const fromVault = async () => {
    const hit = await keptBlock(id)
    if (hit) return overlayPending(hit.block, queuedOps())
    const created = pendingBlock(id, queuedOps())
    if (created) markServedFromVault([id], Date.now())
    return created
  }
  if (servingFromVault()) {
    const hit = await fromVault()
    if (hit) return hit
    if (isOfflineSession()) throw offlineUnavailable()
  }
  try {
    const request = fetchPage(id)
    const offline = whenServingFromVault()
    const won = await Promise.race([
      request.then((b) => ({ b })),
      offline.promise.then(() => null),
    ]).finally(offline.cancel)
    if (won === null) {
      // Went offline while the request waited behind the session gate.
      // At start the last account's vault may not be open yet.
      request.catch(() => undefined)
      let hit = await fromVault()
      if (!hit && !currentVault()) {
        await nextVaultReady(10_000)
        hit = await fromVault()
      }
      if (hit) return hit
    }
    const block = won?.b ?? (await request)
    keepAnswer(null, block)
    return block
  } catch (err) {
    if (!isNetworkFailure(err)) throw err
    const hit = await fromVault()
    if (hit) return hit
    throw err
  }
}

/** The server's copy of a block, never an offline one (a replay decides
 *  a conflict on it). */
export function fetchPage(id: string): Promise<Block> {
  return request<Block>(`/blocks/${id}`)
}

export function updateBlock(
  id: string,
  properties: Record<string, unknown>,
  /** `keepalive` lets the request outlive a closing tab (the browser
   *  caps such bodies at ~64 KB; larger ones just fail). `base`: the
   *  values the edit was made on top of (only `content` is used). */
  opts: { keepalive?: boolean; base?: { content?: unknown } } = {},
): Promise<Block> {
  return request<Block>(`/blocks/${id}`, {
    method: 'PATCH',
    body: { properties, ...(opts.base ? { base: opts.base } : {}) },
    ...(opts.keepalive ? { keepalive: true } : {}),
  })
}

/**
 * editor/anchor-live-editing-server-side — send a page's Yjs state (an
 * update, raw bytes). The server merges it into the page's live
 * document and has stored it when this resolves; sending something it
 * already holds changes nothing.
 */
export function pushLiveState(
  id: string,
  update: Uint8Array,
  opts: { keepalive?: boolean } = {},
): Promise<void> {
  return request<void>(`/blocks/${id}/live-state`, {
    method: 'POST',
    body: new Blob([update as BlobPart], { type: 'application/octet-stream' }),
    ...(opts.keepalive ? { keepalive: true } : {}),
  })
}

export function deleteBlock(id: string): Promise<void> {
  return request<void>(`/blocks/${id}`, { method: 'DELETE' })
}

/**
 * The whole sidebar tree (every page the caller may read), roots first.
 * `onProgress` receives the blocks loaded so far while later pages are
 * still on their way (see `requestAllPages`).
 */
const PAGE_TREE_KEY = 'rest:pageTree'

/** platform/work-offline — the sidebar's tree is kept for an offline
 *  start, without the databases marked "never stored" (nor what they
 *  hold). */
export async function listPageTree(onProgress?: (soFar: Block[]) => void): Promise<Block[]> {
  if (guestToken || deviceMode) return requestAllPages<Block>('/blocks/pages/tree', onProgress)
  const fromVault = async () => {
    const tree = (await keptAnswer(PAGE_TREE_KEY, { mark: false }))?.data as Block[] | undefined
    return tree && overlayPending(tree, queuedOps(), { tree: true })
  }
  if (servingFromVault()) {
    const hit = await fromVault()
    if (hit) return hit
    if (isOfflineSession()) throw offlineUnavailable()
  }
  try {
    const request = requestAllPages<Block>('/blocks/pages/tree', onProgress)
    const offline = whenServingFromVault()
    const won = await Promise.race([
      request.then((t) => ({ t })),
      offline.promise.then(() => null),
    ]).finally(offline.cancel)
    if (won === null) {
      // Went offline while the request waited: the kept tree answers.
      // At start the last account's vault may not be open yet.
      request.catch(() => undefined)
      let hit = await fromVault()
      if (!hit && !currentVault()) {
        await nextVaultReady(10_000)
        hit = await fromVault()
      }
      if (hit) return hit
    }
    const tree = won?.t ?? (await request)
    noteBlocks(tree)
    keepAnswer(
      PAGE_TREE_KEY,
      tree.filter((b) => storagePolicyOf(b.id) !== 'never'),
      [],
      { partialBlocks: true },
    )
    return tree
  } catch (err) {
    if (!isNetworkFailure(err)) throw err
    const hit = await fromVault()
    if (hit) return hit
    throw err
  }
}

// GraphQL query functions
//
// All read-side GraphQL queries below are pinned to `requestPolicy:
// 'network-only'`. The default urql policy is `cache-first`, which
// returned stale results after a back-navigation: mutations that touch
// the same blocks are sent over REST (createEntry, updateEntryValues,
// updateViewConfig, updatePropertyOptions, ...) and therefore never
// invalidate urql's document cache. When DatabaseView remounts after
// navigating to a child page and back, the cache-first read returned
// the pre-mutation data and the user only saw the freshest schema /
// entries / view config after a hard reload. `network-only` forces
// every initial mount fetch to hit the server, which is the same
// guarantee REST gives us — at the cost of one extra round-trip per
// mount. Realtime subscriptions (`useBlockChangeSubscription`) keep
// open views up to date during the session, so the cache buys nothing
// here either way.
export async function getBlockGql(id: string): Promise<Block> {
  const result = await graphqlClient
    .query(BLOCK_QUERY, { id }, { requestPolicy: 'network-only' })
    .toPromise()
  if (result.error) {
    throw graphqlApiError(result.error)
  }
  if (!result.data?.block) throw new ApiError('Block not found', 'NOT_FOUND')
  return result.data.block as Block
}

/**
 * Story 2.3 entry values, keyed by property name (canonical casing from
 * the parent collection's schema). Matches the backend `properties.values`
 * JSONB shape. The key is absent on the wire when empty.
 */
export type EntryValues = Record<string, unknown>

/**
 * Story 2.3: create a new database entry (`page`-typed block) under a
 * collection. Omit `title` when undefined to let the backend fall back to
 * "Untitled"; the empty `values` map is dropped on the wire so the
 * request is bit-identical to a plain page creation when no cells are
 * filled.
 */
export function createEntry(
  collectionId: string,
  body: { id?: string; title?: string; values?: EntryValues } = {},
  /** databases/embed-linked-views — the view the entry is created from:
   *  the server prefills what its filters impose without ambiguity. */
  viewId?: string,
): Promise<Block> {
  const payload: Record<string, unknown> = {}
  // platform/work-offline — a client-chosen id makes a resend answer
  // the entry it already created instead of a duplicate.
  if (body.id) payload.id = body.id
  if (body.title !== undefined) payload.title = body.title
  if (body.values && Object.keys(body.values).length > 0) {
    payload.values = body.values
  }
  if (viewId) payload.viewId = viewId
  return request<Block>(`/blocks/${collectionId}/entries`, {
    method: 'POST',
    body: payload,
  })
}

/**
 * Story 2.3: partial update of an entry's values map. Keys with a `null`
 * value delete the cell; keys absent from the map are preserved on the
 * server side.
 */
export function updateEntryValues(
  entryId: string,
  values: EntryValues,
): Promise<Block> {
  return request<Block>(`/blocks/${entryId}/values`, {
    method: 'PATCH',
    body: { values },
  })
}

/**
 * "Make ordinary": the only write that may put a readable value where a
 * protected one is. Every other one is refused by the server.
 */
export function writeOrdinaryValue(
  entryId: string,
  property: string,
  clear: unknown,
): Promise<Block> {
  return request<Block>(`/blocks/${entryId}/values`, {
    method: 'PATCH',
    body: { values: { [property]: clear }, makeOrdinary: true },
  })
}

/**
 * platform/work-offline — a value the server held and a write overwrote
 * although it was not the one the edit was made on (last writer wins).
 * `cell` is the column name, or `title` for a page title.
 */
export interface SupersededValue {
  cell: string
  serverValue: unknown
}

export interface WriteAnswer {
  data: Block
  superseded: SupersededValue[]
}

function writeAnswer(json: { data?: unknown; superseded?: unknown } | undefined): WriteAnswer {
  return {
    data: json?.data as Block,
    superseded: Array.isArray(json?.superseded) ? (json.superseded as SupersededValue[]) : [],
  }
}

/** platform/work-offline — `PATCH …/values` with the value each cell
 *  was edited on; the answer lists the server values overwritten. */
export async function replayEntryValues(
  entryId: string,
  values: EntryValues,
  base?: Record<string, unknown>,
): Promise<WriteAnswer> {
  const json = await requestJson(`/blocks/${entryId}/values`, {
    method: 'PATCH',
    body: { values, ...(base && Object.keys(base).length > 0 ? { base } : {}) },
  })
  return writeAnswer(json)
}

/** platform/work-offline — a title set on top of `baseTitle`; the
 *  answer lists the server title overwritten, if it had moved. */
export async function replayTitle(
  id: string,
  title: string,
  baseTitle?: string,
  opts: { keepalive?: boolean } = {},
): Promise<WriteAnswer> {
  const json = await requestJson(`/blocks/${id}`, {
    method: 'PATCH',
    body: { properties: { title }, ...(baseTitle !== undefined ? { base: { title: baseTitle } } : {}) },
    ...(opts.keepalive ? { keepalive: true } : {}),
  })
  return writeAnswer(json)
}

/**
 * Story 2.3: fetch the direct page-typed children (entries) of a
 * collection via the GraphQL `collectionEntries` resolver. Ordered by
 * `sort_order ASC, created_at ASC` on the server.
 */
export async function listCollectionEntries(collectionId: string): Promise<Block[]> {
  const result = await graphqlClient
    .query(COLLECTION_ENTRIES_QUERY, { collectionId }, { requestPolicy: 'network-only' })
    .toPromise()
  if (result.error) {
    throw graphqlApiError(result.error)
  }
  const entries = result.data?.collectionEntries
  if (!Array.isArray(entries)) {
    throw new ApiError('collectionEntries: unexpected shape', 'UNEXPECTED_RESPONSE')
  }
  return entries as Block[]
}

/**
 * Story 2.4: fetch entries with filter / sort / group-by applied
 * server-side. Always sends `filters` and `sorts` as arrays (empty
 * when no config is active) so the GraphQL operation's `$filters: [
 * FilterInput!]` variable never receives a literal `null` — urql
 * rejects that against the non-null inner type. The server fast-path
 * branches on `filters.is_empty() && sorts.is_empty() && group_by.is_none()`
 * so empty arrays still trigger the Story 2.3 codepath.
 */
export function filteredEntriesVariables(
  collectionId: string,
  config: Pick<ViewConfig, 'filters' | 'sorts' | 'groupBy'>,
) {
  // GraphQL enum wire format is SHOUTY_SNAKE_CASE (async-graphql
  // default). Our canonical frontend representation is snake_case to
  // match the REST PATCH serde shape; uppercase only on the wire.
  return {
    collectionId,
    filters: config.filters.map((f) => ({
      property: f.property,
      operator: f.operator.toUpperCase(),
      value: f.value === undefined ? null : f.value,
    })),
    sorts: config.sorts.map((s) => ({
      property: s.property,
      direction: s.direction.toUpperCase(),
    })),
    groupBy: config.groupBy,
  }
}

/** Entries as one view shows them (the offline catch-up asks the very
 *  same read, see `filteredEntriesVariables`). */
export async function listFilteredCollectionEntries(
  collectionId: string,
  config: ViewConfig,
): Promise<Block[]> {
  const variables = filteredEntriesVariables(collectionId, config)

  const result = await graphqlClient
    .query(FILTERED_COLLECTION_ENTRIES_QUERY, variables, {
      requestPolicy: 'network-only',
    })
    .toPromise()
  if (result.error) {
    throw graphqlApiError(result.error)
  }
  const entries = result.data?.collectionEntries
  if (!Array.isArray(entries)) {
    throw new ApiError('collectionEntries: unexpected shape', 'UNEXPECTED_RESPONSE')
  }
  return entries as Block[]
}

/**
 * Story 2.4: persist a view block's filter / sort / group-by
 * configuration. Empty arrays / null groupBy clear any prior state.
 * Story 2.5: `viewType` is included on every call — the backend's
 * strip-then-merge helper now also includes `viewType` in the strip
 * list, so clients MUST always send the full config shape.
 */
export function updateViewConfig(viewId: string, config: ViewConfig): Promise<Block> {
  return request<Block>(`/blocks/${viewId}/view-config`, {
    method: 'PATCH',
    body: {
      viewType: config.viewType,
      filters: config.filters,
      sorts: config.sorts,
      groupBy: config.groupBy,
      hiddenProperties: config.hiddenProperties,
      hiddenOptions: config.hiddenOptions,
    },
  })
}

/** databases/embed-linked-views — insert a linked view of a database
 *  into a page. It starts as a copy of the database's first view. */
export function createLinkedView(pageId: string, sourceCollectionId: string): Promise<Block> {
  return request<Block>(`/blocks/${pageId}/linked-views`, {
    method: 'POST',
    body: { sourceCollectionId },
  })
}

/** Replace a linked view's settings (write on its page). */
export function updateLinkedViewConfig(viewId: string, config: ViewConfig): Promise<Block> {
  return request<Block>(`/blocks/${viewId}/linked-view-config`, {
    method: 'PATCH',
    body: {
      viewType: config.viewType,
      filters: config.filters,
      sorts: config.sorts,
      groupBy: config.groupBy,
      hiddenProperties: config.hiddenProperties,
      hiddenOptions: config.hiddenOptions,
    },
  })
}

/** An independent copy of a linked view under another page (paste). */
export function copyLinkedView(viewId: string, parentId: string): Promise<Block> {
  return request<Block>(`/blocks/${viewId}/linked-view-copy`, {
    method: 'POST',
    body: { parentId },
  })
}

/** A linked view and the database it shows. */
export async function getLinkedView(id: string): Promise<{ view: Block; source: Block }> {
  const result = await graphqlClient
    .query(LINKED_VIEW_QUERY, { id }, { requestPolicy: 'network-only' })
    .toPromise()
  if (result.error) {
    throw graphqlApiError(result.error)
  }
  const data = result.data?.linkedView
  if (!data?.view || !data?.source) throw new ApiError('Block not found', 'NOT_FOUND')
  return { view: data.view as Block, source: data.source as Block }
}

/**
 * Every view of a collection, in tab order. The server creates a
 * default "Table" view when the collection has none, so the list is
 * never empty for a readable collection.
 */
export async function getCollectionViews(collectionId: string): Promise<Block[]> {
  const result = await graphqlClient
    .query(COLLECTION_VIEWS_QUERY, { collectionId }, { requestPolicy: 'network-only' })
    .toPromise()
  if (result.error) {
    throw graphqlApiError(result.error)
  }
  const views = result.data?.collectionViews
  if (!Array.isArray(views)) {
    throw new ApiError('collectionViews: unexpected shape', 'UNEXPECTED_RESPONSE')
  }
  return views as Block[]
}

/** Append a new view to a database; `name` defaults to the
 *  presentation's label. */
export function createView(
  collectionId: string,
  viewType: ViewType,
  name?: string,
): Promise<Block> {
  return request<Block>(`/blocks/${collectionId}/views`, {
    method: 'POST',
    body: name === undefined ? { viewType } : { viewType, name },
  })
}

export function renameView(viewId: string, name: string): Promise<Block> {
  return request<Block>(`/blocks/${viewId}/view-name`, {
    method: 'PATCH',
    body: { name },
  })
}

/** Copy a view (presentation + settings), placed right after it. */
export function duplicateView(viewId: string): Promise<Block> {
  return request<Block>(`/blocks/${viewId}/view-duplicate`, { method: 'POST' })
}

/** The server refuses to delete the last view of a database. */
export function deleteView(viewId: string): Promise<void> {
  return request<void>(`/blocks/${viewId}/view`, { method: 'DELETE' })
}

/** `viewIds` must list every view of the database, in the new order. */
export function reorderViews(collectionId: string, viewIds: string[]): Promise<Block[]> {
  return request<Block[]>(`/blocks/${collectionId}/view-order`, {
    method: 'PATCH',
    body: { viewIds },
  })
}

/** Remember the open view on the collection for the next visit. */
export function setActiveView(collectionId: string, viewId: string): Promise<Block> {
  return request<Block>(`/blocks/${collectionId}/active-view`, {
    method: 'PATCH',
    body: { activeViewId: viewId },
  })
}

/**
 * Story 2.10 — title-prefix search over a target collection's entries.
 * Powers the Relation cell's popover picker. Server caps results at 50;
 * empty `query` returns the most-recently-updated 50.
 *
 * `excludeEntryId` is the self-relation guard: pass when the picker
 * renders inside a row of the same target collection so the source
 * row's own id is dropped from the listbox (no "self" pick).
 */
export async function searchCollectionEntries(
  collectionId: string,
  query: string,
  options: { limit?: number; excludeEntryId?: string } = {},
): Promise<Block[]> {
  const variables: Record<string, unknown> = {
    collectionId,
    query,
    limit: options.limit ?? 50,
  }
  if (options.excludeEntryId) {
    variables.excludeEntryId = options.excludeEntryId
  }
  const result = await graphqlClient
    .query(SEARCH_COLLECTION_ENTRIES_QUERY, variables, {
      requestPolicy: 'network-only',
    })
    .toPromise()
  if (result.error) {
    throw graphqlApiError(result.error)
  }
  const entries = result.data?.searchCollectionEntries
  if (!Array.isArray(entries)) {
    throw new ApiError(
      'searchCollectionEntries: unexpected shape',
      'UNEXPECTED_RESPONSE',
    )
  }
  return entries as Block[]
}

/** Server-side cap on ids per `blocksByIds` request. */
const BLOCKS_BY_IDS_MAX = 200

/**
 * Story 2.10 — batched id-resolver for Relation chip titles. One round-
 * trip per visible-relation-set change in TableView; soft-deleted ids
 * drop silently (the chip renders as "Unresolved").
 *
 * Returns an empty array when `ids` is empty (no network call). The
 * server refuses more than 200 ids per request, and a table resolves
 * the relation targets of ALL its entries, so a large table easily
 * exceeds that: split into chunks and merge.
 */
export async function getBlocksByIds(ids: string[]): Promise<Block[]> {
  if (ids.length === 0) return []
  const chunks: string[][] = []
  for (let i = 0; i < ids.length; i += BLOCKS_BY_IDS_MAX) {
    chunks.push(ids.slice(i, i + BLOCKS_BY_IDS_MAX))
  }
  const results = await Promise.all(chunks.map(fetchBlocksByIds))
  return results.flat()
}

async function fetchBlocksByIds(ids: string[]): Promise<Block[]> {
  const result = await graphqlClient
    .query(BLOCKS_BY_IDS_QUERY, { ids }, { requestPolicy: 'network-only' })
    .toPromise()
  if (result.error) {
    throw graphqlApiError(result.error)
  }
  const blocks = result.data?.blocksByIds
  if (!Array.isArray(blocks)) {
    throw new ApiError('blocksByIds: unexpected shape', 'UNEXPECTED_RESPONSE')
  }
  return blocks as Block[]
}

/**
 * Story 2.5: replace a Select property's option list on a collection.
 * The rename-cascade (same id, new name) runs inside the backend's
 * locked transaction — stored cells get rewritten atomically.
 */
/** polish-columns — delete a column: its values are lost in every
 *  entry, and the database's views forget it. Returns the updated
 *  collection. */
export function deleteProperty(collectionId: string, name: string): Promise<Block> {
  return request<Block>(`/blocks/${collectionId}/properties`, {
    method: 'DELETE',
    body: { name },
  })
}

export function updatePropertyOptions(
  collectionId: string,
  name: string,
  options: SelectOption[],
): Promise<Block> {
  return request<Block>(`/blocks/${collectionId}/property-options`, {
    method: 'PATCH',
    body: { name, options },
  })
}

/**
 * `databases/compute-columns` — change a column's formula, rollup or
 * footer total. `total: null` removes the total; an omitted key leaves
 * that part untouched.
 */
export function updatePropertyCalculation(
  collectionId: string,
  name: string,
  change: { formula?: string; rollup?: RollupConfig; total?: Aggregate | null },
): Promise<Block> {
  return request<Block>(`/blocks/${collectionId}/property-calculation`, {
    method: 'PATCH',
    body: { name, ...change },
  })
}

/** `databases/compute-columns` — footer totals keyed by column name. */
export async function getCollectionTotals(
  collectionId: string,
  filters: Filter[],
): Promise<Record<string, unknown>> {
  const variables = {
    collectionId,
    filters: filters.map((f) => ({
      property: f.property,
      operator: f.operator.toUpperCase(),
      value: f.value === undefined ? null : f.value,
    })),
  }
  const result = await graphqlClient
    .query(COLLECTION_TOTALS_QUERY, variables, { requestPolicy: 'network-only' })
    .toPromise()
  if (result.error) {
    throw graphqlApiError(result.error)
  }
  const totals = result.data?.collectionTotals
  if (typeof totals !== 'object' || totals === null || Array.isArray(totals)) {
    throw new ApiError('collectionTotals: unexpected shape', 'UNEXPECTED_RESPONSE')
  }
  return totals as Record<string, unknown>
}

/** `databases/compute-columns` — databases with a relation pointing here. */
export async function getIncomingRelations(collectionId: string): Promise<Block[]> {
  const result = await graphqlClient
    .query(INCOMING_RELATIONS_QUERY, { collectionId }, { requestPolicy: 'network-only' })
    .toPromise()
  if (result.error) {
    throw graphqlApiError(result.error)
  }
  const blocks = result.data?.incomingRelations
  if (!Array.isArray(blocks)) {
    throw new ApiError('incomingRelations: unexpected shape', 'UNEXPECTED_RESPONSE')
  }
  return blocks as Block[]
}

export function movePage(
  id: string,
  parentId: string | null,
  sortOrder: number,
): Promise<Block> {
  return request<Block>(`/blocks/${id}/move`, {
    method: 'PATCH',
    body: { parentId, sortOrder },
  })
}

export function duplicatePage(id: string): Promise<Block> {
  return request<Block>(`/blocks/${id}/duplicate`, { method: 'POST' })
}

/** editor/run-action-buttons — when the run happens, on this device. */
export interface ActionRunClock {
  today: string
  now: string
  todayText: string
  nowText: string
}

export interface ActionStepReport {
  id: string
  type: string
  status: 'done' | 'failed' | 'skipped'
  blockId?: string
  /** Nodes to insert below the button (insert "here"). */
  insert?: unknown[]
  code?: string
}

export interface ActionRunReport {
  outcome: 'done' | 'failed'
  steps: ActionStepReport[]
  /** 1-based. */
  failedStep?: number
  open?: { kind: 'page'; pageId: string } | { kind: 'url'; url: string }
}

/** Run an action button's steps with the caller's rights. `hostId` is
 *  the page (or entry) holding the button. */
export function runActions(
  hostId: string,
  body: { label: string; actions: unknown; clock: ActionRunClock },
): Promise<ActionRunReport> {
  return request<ActionRunReport>(`/blocks/${hostId}/actions/run`, { method: 'POST', body })
}

export function searchPages(query: string): Promise<Block[]> {
  const q = encodeURIComponent(query)
  return request<Block[]>(`/blocks/pages/search?q=${q}`)
}

export function listTrashedPages(): Promise<Block[]> {
  return requestAllPages<Block>('/blocks/trash')
}

export function restorePage(id: string): Promise<Block> {
  return request<Block>(`/blocks/${id}/restore`, { method: 'POST' })
}

export function permanentDeleteBlock(id: string): Promise<void> {
  return request<void>(`/blocks/${id}/permanent`, { method: 'DELETE' })
}

export interface UnfurlResult {
  url: string
  title: string | null
  description: string | null
  image: string | null
  favicon: string | null
  siteName: string | null
}

export function unfurlUrl(url: string): Promise<UnfurlResult> {
  return request<UnfurlResult>(`/unfurl?url=${encodeURIComponent(url)}`)
}

export interface FileMetadata {
  id: string
  filename: string
  mimeType: string
  sizeBytes: number
  storagePath: string
  uploadedBy: string | null
  createdAt: string
  /** Short-lived address to show the upload before a page references it. */
  signedUrl: string
  signedUrlExpiresAt: string
  /** access/enforce-encryption-tiers — set for a file encrypted on the
   *  client: the bytes are ciphertext (`lib/crypto/files.ts`). */
  encryption?: { v: 1; level: 'secret' | 'yubikey'; alg: 'A256GCM'; kv: number; iv: string; preview?: string }
}

export function uploadFile(file: File): Promise<FileMetadata> {
  const formData = new FormData()
  formData.append('file', file)
  return request<FileMetadata>('/files/upload', {
    method: 'POST',
    body: formData,
  })
}

/** The canonical address stored in content. Never served as is: render
 *  through `useSignedFileUrl` (lib/fileUrls.ts). */
export function fileUrl(id: string): string {
  return `/api/files/${id}`
}

export interface BlockFileUrls {
  /** File id → signed address. */
  urls: Record<string, string>
  expiresAt: string
}

/** Signed addresses for the uploads a block references. */
export function blockFileUrls(blockId: string): Promise<BlockFileUrls> {
  return request<BlockFileUrls>(`/blocks/${blockId}/file-urls`)
}

// =====================================================================
// Story 4.3 — Permission Sharing (Grant / Revoke / List + Household).
// =====================================================================

export interface GrantPermissionInput {
  objectId: string
  relation: Relation
  subjectType: PermissionSubjectType
  subjectId: string
  [key: string]: unknown
}

/** Story 4.3 — grant a permission tuple. Returns the new (or existing
 * idempotent) tuple id. */
export async function grantPermission(input: GrantPermissionInput): Promise<{ id: string }> {
  return request<{ id: string }>('/permissions', {
    method: 'POST',
    body: input,
  })
}

/** Story 4.3 — revoke a permission tuple. Cascades server-side. */
export async function revokePermission(tupleId: string): Promise<void> {
  return request<void>(`/permissions/${tupleId}`, { method: 'DELETE' })
}

/** Story 4.3 — REST fallback for `permissionsByObject` (the production
 * surface is the GraphQL query, used by `useShareDialogPermissions`). */
export async function listPermissionsByObject(objectId: string): Promise<PermissionTuple[]> {
  return request<PermissionTuple[]>(`/permissions/by-object/${objectId}`)
}

/** Story 4.3 — GraphQL fetch for the dialog access list. */
export async function listPermissionsByObjectGql(objectId: string): Promise<PermissionTuple[]> {
  const result = await graphqlClient
    .query<{ permissionsByObject: PermissionTuple[] }>(
      PERMISSIONS_BY_OBJECT_QUERY,
      { objectId },
      { requestPolicy: 'network-only' },
    )
    .toPromise()
  if (result.error) {
    throw graphqlApiError(result.error)
  }
  return result.data?.permissionsByObject ?? []
}

/** Story 4.3 — caller's effective role on a block; `'none'` when no access. */
export async function getEffectiveRoleOnBlock(blockId: string): Promise<EffectiveRole> {
  const result = await graphqlClient
    .query<{ effectiveRoleOnBlock: EffectiveRole }>(
      EFFECTIVE_ROLE_ON_BLOCK_QUERY,
      { blockId },
      { requestPolicy: 'network-only' },
    )
    .toPromise()
  if (result.error) {
    throw graphqlApiError(result.error)
  }
  return result.data?.effectiveRoleOnBlock ?? 'none'
}

export interface HouseholdGroupOutput {
  id: string
  name: string
}

/** Story 4.3 — idempotent find-or-create for the household group. */
export async function createHouseholdGroup(): Promise<HouseholdGroupOutput> {
  return request<HouseholdGroupOutput>('/groups/household', { method: 'POST' })
}

export interface HouseholdMember {
  userId: string
  email: string
}

/** Story 4.3 — list the household group's members. */
export async function listHouseholdMembers(): Promise<HouseholdMember[]> {
  return request<HouseholdMember[]>('/groups/household/members')
}

/** Story 4.3 — add a user to a group. */
export async function addHouseholdMember(
  groupId: string,
  userId: string,
): Promise<{ inserted: boolean }> {
  return request<{ inserted: boolean }>(`/groups/${groupId}/members`, {
    method: 'POST',
    body: { userId },
  })
}

/** Story 4.3 — remove a user from a group. */
export async function removeHouseholdMember(groupId: string, userId: string): Promise<void> {
  return request<void>(`/groups/${groupId}/members/${userId}`, { method: 'DELETE' })
}

export interface UserSummary {
  id: string
  email: string
}

/** Story 4.3 — minimal `{id, email}` list for the v1 user picker. */
export async function listUsers(): Promise<UserSummary[]> {
  return request<UserSummary[]>('/users')
}

// =====================================================================
// Story 4.4 — Guest sharing links.
// =====================================================================

export interface CreateShareLinkInput {
  objectId: string
  /** Optional explicit scope; omitted → backend defaults to [objectId]. */
  scopedBlocks?: string[]
  expiresInSeconds: number
  [key: string]: unknown
}

export interface CreateShareLinkOutput {
  id: string
  url: string
  expiresAt: string
}

/** Story 4.4 — mint a guest sharing link. Returns the one-time URL. */
export async function createShareLink(
  input: CreateShareLinkInput,
): Promise<CreateShareLinkOutput> {
  return request<CreateShareLinkOutput>('/share-tokens', {
    method: 'POST',
    body: input,
  })
}

/** Story 4.4 — list active (non-revoked, non-expired) links for an object. */
export async function listShareLinks(objectId: string): Promise<ShareLink[]> {
  return request<ShareLink[]>(`/share-tokens/by-object/${objectId}`)
}

/** Story 4.4 — revoke a guest link. Idempotent (204). */
export async function revokeShareLink(tokenId: string): Promise<void> {
  return request<void>(`/share-tokens/${tokenId}`, { method: 'DELETE' })
}

/**
 * Story 4.4 — resolve the current guest session's anchor + scope.
 * Called by `<GuestView>` to dispatch to the right read-only view.
 * The request carries the `X-Share-Token` header (set via
 * `registerGuestToken`). Throws on an invalid / expired link.
 */
export async function getShareTokenContext(): Promise<ShareTokenContext> {
  const result = await graphqlClient
    .query<{ shareTokenContext: ShareTokenContext }>(
      SHARE_TOKEN_CONTEXT_QUERY,
      {},
      { requestPolicy: 'network-only' },
    )
    .toPromise()
  if (result.error) {
    throw graphqlApiError(result.error)
  }
  if (!result.data?.shareTokenContext) {
    throw new ApiError('Share link not found', 'NOT_FOUND')
  }
  return result.data.shareTokenContext
}

// =====================================================================
// platform/back-up-and-restore — backup health for the sidebar.
// =====================================================================

export interface BackupStatus {
  /** False when the server has no backup passphrase: nothing is saved. */
  configured: boolean
  intervalHours: number
  keep: number
  lastAttemptAt: string | null
  lastSuccessAt: string | null
  /** The operator's English detail; the screen shows `lastErrorCode`. */
  lastError: string | null
  lastErrorCode?: string | null
  lastErrorParams?: Record<string, unknown> | null
  lastSizeBytes: number | null
  archiveCount: number
}

export async function getBackupStatus(): Promise<BackupStatus> {
  return request<BackupStatus>('/backups/status')
}

// =====================================================================
// platform/export-data — download everything the user owns as a zip.
// =====================================================================

export interface DataExport {
  blob: Blob
  fileName: string
  /** Uploads the content references but the server could not find. */
  missingFiles: number
}

/**
 * A signed-in GET whose answer is bytes, not JSON (an attachment, an
 * image). A refusal throws the server's `ApiError`, like `apiRequest`.
 */
export async function apiBlob(url: string): Promise<{ blob: Blob; contentType: string }> {
  const response = await fetchWithRefresh(url, {})
  if (!response.ok) {
    const json = await response.json().catch(() => null)
    throw new ApiError(
      json?.error?.message ?? `Request failed (${response.status})`,
      typeof json?.error?.code === 'string' ? json.error.code : 'HTTP_ERROR',
      undefined,
      response.status,
      undefined,
      json?.error?.details?.params,
    )
  }
  return { blob: await response.blob(), contentType: response.headers.get('content-type') ?? '' }
}

export async function downloadDataExport(): Promise<DataExport> {
  const response = await fetchWithRefresh('/export', {})
  if (!response.ok) {
    const json = await response.json().catch(() => null)
    throw new ApiError(
      json?.error?.message ?? `Export failed (${response.status})`,
      typeof json?.error?.code === 'string' ? json.error.code : 'HTTP_ERROR',
      undefined,
      response.status,
    )
  }
  const disposition = response.headers.get('content-disposition') ?? ''
  const fileName = /filename="([^"]+)"/.exec(disposition)?.[1] ?? 'devotion-export.zip'
  const missingFiles = Number(response.headers.get('x-export-missing-files') ?? 0) || 0
  return { blob: await response.blob(), fileName, missingFiles }
}

// =====================================================================
// platform/import-existing-data — bring a Notion export, a zip of notes,
// a Markdown or a CSV file in. Preview first (nothing written), then run
// with the column choices; the file is sent both times.
// =====================================================================

export type ImportColumnType =
  | 'text'
  | 'number'
  | 'date'
  | 'boolean'
  | 'select'
  | 'multi-select'
  | 'file'

export interface ImportColumnPreview {
  index: number
  name: string
  inferredType: ImportColumnType
  /** What the import will do with the options sent: a type, or skip. */
  type: ImportColumnType | 'skip'
  samples: string[]
}

export interface ImportDatabasePreview {
  key: string
  title: string
  path: string
  rows: number
  titleColumn: number
  columns: ImportColumnPreview[]
}

export interface ImportTreeNode {
  title: string
  kind: 'page' | 'database'
  rows: number
  children: ImportTreeNode[]
}

export interface ImportProblem {
  path: string
  /** What happened (`IMPORT_*`), shown translated with `params`. */
  code: string
  params?: Record<string, unknown>
  /** The same in English, for logs. */
  message: string
}

export interface ImportPreview {
  format: 'notion' | 'archive' | 'markdown' | 'csv'
  pages: number
  entries: number
  files: number
  alreadyImported: number
  tree: ImportTreeNode[]
  treeTruncated: boolean
  databases: ImportDatabasePreview[]
  problems: ImportProblem[]
}

export interface ImportOptions {
  databases: Record<
    string,
    {
      titleColumn?: number
      columns: { index: number; type: ImportColumnType | 'skip' }[]
    }
  >
}

export interface ImportReport {
  created: { pages: number; databases: number; entries: number; files: number }
  alreadyImported: number
  problems: ImportProblem[]
  moreProblems: number
  /** Top-level pages and databases of the import. */
  roots: string[]
}

function importForm(file: File, options?: ImportOptions): FormData {
  const form = new FormData()
  if (options) form.append('options', JSON.stringify(options))
  form.append('file', file)
  return form
}

export function previewImport(file: File, options?: ImportOptions): Promise<ImportPreview> {
  return request<ImportPreview>('/import/preview', {
    method: 'POST',
    body: importForm(file, options),
  })
}

export function runImport(file: File, options: ImportOptions): Promise<ImportReport> {
  return request<ImportReport>('/import', { method: 'POST', body: importForm(file, options) })
}

// =====================================================================
// editor/restore-page-history — earlier versions of a page or entry.
// Restoring has no endpoint of its own: it goes through the editor and
// the ordinary saves (see PageView).
// =====================================================================

export interface PageRevisionAuthor {
  id: string
  /** Null when the author is not (or no longer) a user. */
  email: string | null
}

export interface PageRevisionSummary {
  id: string
  /** Everyone whose saves went into this version, in order. Empty for
   *  the state kept from before history was recorded. */
  authors: PageRevisionAuthor[]
  title: string | null
  createdAt: string
  updatedAt: string
}

/** The restorable part of a page: title, body, entry values. */
export interface PageRevisionProperties {
  title?: string
  content?: unknown[]
  values?: Record<string, unknown>
}

export interface PageRevision {
  id: string
  authors: string[]
  createdAt: string
  updatedAt: string
  properties: PageRevisionProperties
  /** The version just before this one, to show what changed. */
  previousProperties: PageRevisionProperties | null
}

export function listPageHistory(pageId: string): Promise<PageRevisionSummary[]> {
  return requestAllPages<PageRevisionSummary>(`/blocks/${pageId}/history`)
}

export function getPageRevision(pageId: string, revisionId: string): Promise<PageRevision> {
  return request<PageRevision>(`/blocks/${pageId}/history/${revisionId}`)
}

// ----------- access/register-devices ------------

export type DeviceKind = 'trusted' | 'restricted'
/** Write actions a restricted device may hold on its databases. */
export type DeviceAction = 'create_entry' | 'update_entry'

export interface Device {
  id: string
  name: string
  kind: DeviceKind
  allowedDatabases: string[]
  allowedDashboards: string[]
  allowedActions: DeviceAction[]
  /** `pending` — waiting for its link; `expired` — the link ran out. */
  status: 'pending' | 'expired' | 'paired'
  pairingExpiresAt: string | null
  lastSeenAt: string | null
  createdAt: string
}

export interface NewDeviceInput {
  name: string
  kind: DeviceKind
  allowedDatabases?: string[]
  allowedDashboards?: string[]
  allowedActions?: DeviceAction[]
}

export interface DevicePairing {
  device: Device
  /** Open on the new device; shown once. */
  pairingUrl: string
  pairingExpiresAt: string | null
}

export function listDevices(): Promise<Device[]> {
  return request<Device[]>('/devices')
}

export function registerDevice(input: NewDeviceInput): Promise<DevicePairing> {
  return request<DevicePairing>('/devices', { method: 'POST', body: { ...input } })
}

export function renameDevice(id: string, name: string): Promise<Device> {
  return request<Device>(`/devices/${id}`, { method: 'PATCH', body: { name } })
}

export function revokeDevice(id: string): Promise<void> {
  return request<void>(`/devices/${id}`, { method: 'DELETE' })
}

export function renewDevicePairing(id: string): Promise<DevicePairing> {
  return request<DevicePairing>(`/devices/${id}/pairing`, { method: 'POST' })
}

export type PairResult =
  | ({ kind: 'trusted' } & LoginResponse)
  | { kind: 'restricted'; deviceId: string; name: string }

/** Exchange a pairing code for this device's credential. A trusted
 *  device gets a normal session (refresh cookie); a restricted one its
 *  device cookie. */
export function pairDevice(code: string): Promise<PairResult> {
  return request<PairResult>('/devices/pair', {
    method: 'POST',
    body: { code },
    anonymous: true,
  })
}

/** Forget this browser's device cookie. Revokes nothing. */
export function unpairDevice(): Promise<void> {
  return request<void>('/devices/unpair', { method: 'POST', anonymous: true })
}

export interface DeviceSelf {
  id: string
  name: string
  allowedActions: DeviceAction[]
  dashboards: { id: string; title: string }[]
  /** Its allowed databases it can still read: with its dashboards, all
   *  a wall may keep a copy of. Absent from an older server. */
  databases?: string[]
}

/** The paired device's own view of itself (device mode only). */
export function getDeviceSelf(): Promise<DeviceSelf> {
  return request<DeviceSelf>('/devices/me')
}

// =====================================================================
// access/build-audit-log — the security journal (administrators only;
// anyone else gets 404).
// =====================================================================

export type AuditCategory = 'sign_in' | 'permissions' | 'sharing' | 'data' | 'system' | 'devices'

export interface AuditEntry {
  id: number
  occurredAt: string
  event: string
  category: AuditCategory | null
  /** 'user' | 'guest' | 'device' | 'system' | 'anonymous' (failed sign-in). */
  actorType: string
  actorId: string | null
  actorLabel: string | null
  objectId: string | null
  /** Present only for an object the reader may open. */
  objectTitle: string | null
  details: Record<string, unknown>
}

export interface AuditPage {
  entries: AuditEntry[]
  /** Cursor for the next (older) page; null at the end. */
  nextCursor: string | null
}

export interface AuditFilters {
  category?: AuditCategory
  actor?: string
  object?: string
  /** ISO timestamps; `to` is exclusive. */
  from?: string
  to?: string
  /** `nextCursor` of the previous page. */
  cursor?: string
  limit?: number
}

export async function listAuditEvents(filters: AuditFilters = {}): Promise<AuditPage> {
  const page = await requestPage<AuditEntry>(withQuery('/audit', { ...filters }))
  return { entries: page.items, nextCursor: page.nextCursor }
}

// =====================================================================
// global-query/rebuild-index — rebuild the search index, follow progress.
// =====================================================================

export interface SemanticIndexStatus {
  running: boolean
  /** 0 to 1. */
  progress: number
  startedAt: string | null
  finishedAt: string | null
  /** The last run failed (details in the server log). */
  failed: boolean
}

export function getSemanticIndexStatus(): Promise<SemanticIndexStatus> {
  return request<SemanticIndexStatus>('/semantic-index/status')
}

/** Starts a rebuild, or joins the one already running. */
export function rebuildSemanticIndex(): Promise<SemanticIndexStatus> {
  return request<SemanticIndexStatus>('/semantic-index/rebuild', { method: 'POST' })
}

// =====================================================================
// global-query/query-across-databases — one question over every
// readable database, through the semantic index.
// =====================================================================

export type GlobalConditionKind = 'date' | 'number' | 'text'
export type GlobalConditionOp = 'eq' | 'ne' | 'lt' | 'lte' | 'gt' | 'gte' | 'contains'

export interface GlobalCondition {
  kind: GlobalConditionKind
  op: GlobalConditionOp
  /** RFC 3339 for dates, a decimal string for numbers. */
  value: string
}

export interface GlobalQuery {
  tags: SemanticTag[]
  conditions?: GlobalCondition[]
  limit?: number
}

/** One value of one entry that answered the query. */
export interface GlobalMatch {
  entryId: string
  entryTitle: string
  databaseId: string
  property: string
  tag: SemanticTag
  valueDate?: string
  /** Decimal string: never a float. */
  valueNumber?: string
  valueText?: string
  /** The cell is encrypted: the value above is its clear hint only, never
   *  to be written back. */
  protected?: boolean
}

export interface GlobalQueryResult {
  matches: GlobalMatch[]
  databases: { id: string; title: string }[]
  /** More values matched than the limit. */
  truncated: boolean
}

export function queryAcrossDatabases(q: GlobalQuery): Promise<GlobalQueryResult> {
  return request<GlobalQueryResult>('/global-query', {
    method: 'POST',
    body: { ...q },
  })
}

/** A readable database whose indexed properties carry a requested tag. */
export interface GlobalQuerySource {
  id: string
  title: string
  /** The caller may add entries here. */
  canWrite: boolean
  properties: { name: string; type: PropertyType; tags: SemanticTag[] }[]
}

export function listGlobalQuerySources(tags: SemanticTag[]): Promise<GlobalQuerySource[]> {
  return request<GlobalQuerySource[]>(
    `/global-query/sources?tags=${encodeURIComponent(tags.join(','))}`,
  )
}

// =====================================================================
// global-query/save-global-views — a cross-database query saved as a
// view. The view stores the question only; its answer is computed at
// every open, with the reader's own access.
// =====================================================================

/** The saved question of a view (`properties.query`), or null when the
 *  stored value is not one. */
export function parseSavedQuery(properties: Record<string, unknown>): GlobalQuery | null {
  const q = properties.query as Partial<GlobalQuery> | undefined
  if (!q || typeof q !== 'object' || !Array.isArray(q.tags)) return null
  return {
    tags: q.tags,
    conditions: Array.isArray(q.conditions) ? q.conditions : [],
    ...(typeof q.limit === 'number' ? { limit: q.limit } : {}),
  }
}

export function createGlobalView(
  init: { title?: string; query?: GlobalQuery } = {},
): Promise<Block> {
  return request<Block>('/global-views', { method: 'POST', body: { ...init } })
}

export function getGlobalViewResults(id: string): Promise<GlobalQueryResult> {
  return request<GlobalQueryResult>(`/global-views/${id}/results`)
}

export function setGlobalViewQuery(id: string, query: GlobalQuery): Promise<Block> {
  return request<Block>(`/global-views/${id}/query`, { method: 'PUT', body: { ...query } })
}

// =====================================================================
// calendar-server/serve-caldav — app passwords for calendar apps.
// =====================================================================

export interface AppPassword {
  id: string
  name: string
  createdAt: string
  lastUsedAt: string | null
}

/** Returned once at creation: `password` cannot be read again. */
export interface CreatedAppPassword extends AppPassword {
  password: string
}

export function listAppPasswords(): Promise<AppPassword[]> {
  return request<AppPassword[]>('/app-passwords')
}

export function createAppPassword(name: string): Promise<CreatedAppPassword> {
  return request<CreatedAppPassword>('/app-passwords', { method: 'POST', body: { name } })
}

export function revokeAppPassword(id: string): Promise<void> {
  return request<void>(`/app-passwords/${id}`, { method: 'DELETE' })
}

// =====================================================================
// intelligence/open-to-external-agents — tokens for MCP clients.
// =====================================================================

export interface AgentToken {
  id: string
  name: string
  expiresAt: string
  createdAt: string
  lastUsedAt: string | null
  /** intelligence/connect-claude-everywhere — granted by OAuth consent
   *  (a claude.ai connector), renewed on its own; `expiresAt` is when it
   *  dies if left unused. */
  connector: boolean
}

/** Returned once at creation: `token` cannot be read again. */
export interface CreatedAgentToken extends AgentToken {
  token: string
}

export function listAgentTokens(): Promise<AgentToken[]> {
  return request<AgentToken[]>('/agent-tokens')
}

export function createAgentToken(name: string): Promise<CreatedAgentToken> {
  return request<CreatedAgentToken>('/agent-tokens', { method: 'POST', body: { name } })
}

export function revokeAgentToken(id: string): Promise<void> {
  return request<void>(`/agent-tokens/${id}`, { method: 'DELETE' })
}

/** intelligence/share-with-agents — `local`: tokens pasted into a client
 * on one's machines; `mobile`: connectors granted through OAuth. */
export type AgentChannel = 'local' | 'mobile'

export interface AgentAccess {
  /** One's two agents, shared with like a person (`subjectType: 'agent'`). */
  subjects: { id: string; channel: AgentChannel }[]
  /** What is shared with them directly; what lies below inherits. */
  shared: { blockId: string; channel: AgentChannel; relation: Relation }[]
}

export function getAgentAccess(): Promise<AgentAccess> {
  return request<AgentAccess>('/agent-access')
}

/** intelligence/show-agent-activity — a block as the panel names it. */
export interface ActivityBlock {
  id: string
  /** `page`, `collection`, `entry`…; `null` once erased for good. */
  blockType: string | null
  title: string
  /** In the space: not in the trash, not erased. */
  alive: boolean
}

export interface ActivityChange {
  opKey: string
  kind:
    | 'created_page'
    | 'created_database'
    | 'created_entry'
    | 'modified_entry'
    | 'added_columns'
    | 'created_view'
    | 'set_cover'
    | 'added_file'
    | 'created_dashboard'
    | 'modified_dashboard'
  block: ActivityBlock
  before: Record<string, unknown> | null
  after: Record<string, unknown> | null
  at: string
  undoneAt: string | null
}

export interface ActivityTask {
  id: string
  request: string
  status: string
  pending: { kind: 'validation' | 'review'; callId: string } | null
  createdAt: string
  updatedAt: string
  changes: ActivityChange[]
}

export type ActivityAlert =
  | { kind: 'newAddress'; address: string; since: string }
  | { kind: 'manyReads'; count: number }

export interface AgentActivity {
  agent: {
    id: string
    name: string
    connector: boolean
    createdAt: string
    expiresAt: string
    lastUsedAt: string | null
    revoked: boolean
  }
  counts: { waiting: number; done: number; reads: number }
  alerts: ActivityAlert[]
  tasks: ActivityTask[]
  reads: { block: ActivityBlock; at: string }[]
}

export function getAgentActivity(tokenId: string): Promise<AgentActivity> {
  return request<AgentActivity>(`/agent-tokens/${tokenId}/activity`)
}

/** What an agent of the person last did to a block; `null` when nothing. */
export interface AgentTouch {
  tokenId: string
  agent: string
  taskId: string
  kind: 'created' | 'modified'
  at: string
}

export async function getAgentTouch(blockId: string): Promise<AgentTouch | null> {
  // Not `request`: its `data ?? envelope` would turn `{ data: null }`
  // (nothing to say) into the envelope itself, a touch with no date.
  const json = await requestJson(`/agent-touch/${blockId}`, {})
  return (json?.data ?? null) as AgentTouch | null
}

/** intelligence/connect-claude-everywhere — who asks for access, if the
 *  redirect address is one the client registered. */
export function getOAuthClient(clientId: string, redirectUri: string): Promise<{ name: string }> {
  const q = new URLSearchParams({ clientId, redirectUri })
  return request<{ name: string }>(`/oauth/client?${q}`)
}

export interface OAuthApproval {
  clientId: string
  redirectUri: string
  codeChallenge: string
  codeChallengeMethod?: string
  state?: string
  resource?: string
}

/** The person approved: where to send the browser, code included. */
export function approveOAuth(body: OAuthApproval): Promise<{ redirectTo: string }> {
  return request<{ redirectTo: string }>('/oauth/approve', { method: 'POST', body: { ...body } })
}

// =====================================================================
// calendar-server/ingest-external-calendars — read-only subscriptions.
// =====================================================================

/** A subscription. Its address is a secret: only its host comes back. */
export interface ExternalCalendar {
  id: string
  name: string
  host: string
  createdAt: string
  lastSyncedAt: string | null
  lastAttemptAt: string | null
  /** Why the last fetch failed, in English (logs); null after a
   *  success. The screen shows `lastErrorCode` with its params. */
  lastError: string | null
  lastErrorCode?: string | null
  lastErrorParams?: Record<string, unknown> | null
  eventCount: number
}

export interface ExternalEvent {
  calendarId: string
  uid: string
  title: string
  location: string | null
  start: string
  end: string
  allDay: boolean
}

export interface ExternalEvents {
  calendars: { id: string; name: string }[]
  events: ExternalEvent[]
  truncated: boolean
}

export function listExternalCalendars(): Promise<ExternalCalendar[]> {
  return request<ExternalCalendar[]>('/external-calendars')
}

/** The server fetches the address first and refuses it if it is not a calendar. */
export function createExternalCalendar(name: string, url: string): Promise<ExternalCalendar> {
  return request<ExternalCalendar>('/external-calendars', { method: 'POST', body: { name, url } })
}

export function refreshExternalCalendar(id: string): Promise<ExternalCalendar> {
  return request<ExternalCalendar>(`/external-calendars/${id}/refresh`, { method: 'POST' })
}

export function deleteExternalCalendar(id: string): Promise<void> {
  return request<void>(`/external-calendars/${id}`, { method: 'DELETE' })
}

export function listExternalEvents(from: string, to: string): Promise<ExternalEvents> {
  return request<ExternalEvents>(
    `/external-calendars/events?from=${encodeURIComponent(from)}&to=${encodeURIComponent(to)}`,
  )
}

// =====================================================================
// platform/report-ui-feedback — a report from the debug picker, stored
// by the server apart from pages (docs/debug-reports.md).
// =====================================================================

export interface DebugReportPayload {
  prompt: string
  elements: {
    tag: string
    id?: string
    classes: string[]
    text: string
    path: string
    components: string[]
    rect: { x: number; y: number; width: number; height: number }
    html: string
  }[]
  context: {
    url: string
    route: string
    pageId?: string
    viewport: { width: number; height: number; devicePixelRatio: number }
    userAgent: string
    appVersion?: string
    commit?: string
    theme?: string
    language?: string
    console: { level: string; message: string; at: string }[]
  }
}

export function sendDebugReport(report: DebugReportPayload): Promise<{ id: string }> {
  return request<{ id: string }>('/debug-reports', { method: 'POST', body: { ...report } })
}
