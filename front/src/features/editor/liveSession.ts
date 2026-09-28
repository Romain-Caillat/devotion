/**
 * editor/anchor-live-editing-server-side — one editor's connection to
 * the live document of a page.
 *
 * The server holds the reference copy. The editor is attached to the
 * shared document only once it holds the server's state (first sync),
 * so it never shows, nor seeds, an empty or stale document: while it
 * connects, the page shows the body loaded over REST, read-only.
 *
 * - No first sync within `connectTimeoutMs`, but a copy of this page
 *   kept from an offline session: the editor attaches to that copy and
 *   works offline; everything is merged when the socket comes back.
 * - No first sync and no copy (the socket cannot get through): the
 *   editor falls back to the REST autosave for this visit. It never
 *   mixes both ways, which would double the text.
 *
 * What the user types is kept in a local copy until the server is
 * known to hold it (a REST push answered). A socket can look connected
 * while it is dead (sleep, Wi-Fi drop: up to ~30 s before y-websocket
 * notices), so "connected" is never taken as "saved": leaving the page
 * or closing the tab with unconfirmed edits pushes them over REST, and
 * the local copy covers the case where even that fails.
 */
import * as Y from 'yjs'
import {
  markPageLive,
  pushState,
  readOfflineState,
  storeHeldState,
  storeOfflineState,
} from '@/lib/liveBody'
import { servingFromVault } from '@/lib/offline/readCache'

export type LiveMode = 'connecting' | 'live' | 'fallback'

export interface LiveProvider {
  readonly isConnected: boolean
  readonly isSynced: boolean
  /** True for a change the socket brought in (someone else's). */
  isRemoteOrigin(origin: unknown): boolean
  connect(): void
  destroy(): void
}

export interface ProviderCallbacks {
  onSyncChange: (isSynced: boolean) => void
}

interface LiveSessionOptions {
  pageId: string
  doc: Y.Doc
  createProvider: (callbacks: ProviderCallbacks) => LiveProvider
  /** Attach the editor to `doc` (it already holds the page). */
  attach: (provider: LiveProvider) => Promise<void> | void
  /** Detach the editor from `doc`. */
  detach: () => void
  onModeChange: (mode: LiveMode) => void
  connectTimeoutMs?: number
}

/** Origin of the offline copy when it is merged back. */
const OFFLINE_COPY = 'devotion-offline-copy'

/** While online, the local copy is rewritten at most this often. */
const STORE_EVERY_MS = 500

export class LiveSession {
  private readonly opts: LiveSessionOptions
  private provider: LiveProvider | null = null
  private mode: LiveMode = 'connecting'
  private attached = false
  private destroyed = false
  private timer: ReturnType<typeof setTimeout> | null = null
  /** Local edits made, and how many of them the server confirmed. */
  private edits = 0
  private confirmed = 0
  private storeTimer: ReturnType<typeof setTimeout> | null = null
  private unmarkLive: (() => void) | null = null
  private settle!: () => void
  /** Resolves once the mode is no longer 'connecting' (or torn down). */
  private readonly settled = new Promise<void>((resolve) => (this.settle = resolve))
  private readonly onDocUpdate = (_update: Uint8Array, origin: unknown) => {
    if (!this.attached || this.provider?.isRemoteOrigin(origin)) return
    const first = this.edits === this.confirmed
    this.edits += 1
    // Written at once for the first unconfirmed edit and while the
    // server cannot hear us; then at most every STORE_EVERY_MS.
    if (first || !this.online()) this.storeCopy()
    else this.scheduleStore()
  }
  private readonly onHide = () => {
    if (document.visibilityState === 'hidden') this.flushOnHide()
  }
  private readonly onPageHide = () => this.flushOnHide()

  constructor(opts: LiveSessionOptions) {
    this.opts = opts
  }

  getMode(): LiveMode {
    return this.mode
  }

  /** The mode once connecting is over: 'live' or 'fallback'. */
  async whenSettled(): Promise<LiveMode> {
    await this.settled
    return this.mode
  }

  start(): void {
    const { doc, createProvider, connectTimeoutMs = 5_000 } = this.opts
    this.unmarkLive = markPageLive(this.opts.pageId)
    this.provider = createProvider({ onSyncChange: (synced) => void this.onSync(synced) })
    doc.on('update', this.onDocUpdate)
    if (typeof window !== 'undefined') {
      window.addEventListener('pagehide', this.onPageHide)
      document.addEventListener('visibilitychange', this.onHide)
    }
    this.provider.connect()
    this.timer = setTimeout(() => void this.onTimeout(), connectTimeoutMs)
  }

  private online(): boolean {
    return !!this.provider && this.provider.isConnected && this.provider.isSynced
  }

  private setMode(mode: LiveMode) {
    this.mode = mode
    this.opts.onModeChange(mode)
    if (mode !== 'connecting') this.settle()
  }

  private get unconfirmed(): boolean {
    return this.edits > this.confirmed
  }

  private storeCopy() {
    if (this.storeTimer) {
      clearTimeout(this.storeTimer)
      this.storeTimer = null
    }
    storeOfflineState(this.opts.pageId, this.opts.doc)
  }

  private scheduleStore() {
    if (this.storeTimer) return
    this.storeTimer = setTimeout(() => {
      this.storeTimer = null
      if (this.unconfirmed) this.storeCopy()
    }, STORE_EVERY_MS)
  }

  /**
   * Push everything the document holds over REST. True once the server
   * has it; the local copy is then dropped, unless edits came in during
   * the push (it is written again for them).
   */
  private async confirm(opts: { keepalive?: boolean } = {}): Promise<boolean> {
    const upTo = this.edits
    const ok = await pushState(this.opts.pageId, this.opts.doc, opts)
    if (ok) {
      this.confirmed = Math.max(this.confirmed, upTo)
      if (this.unconfirmed) this.storeCopy()
    }
    return ok
  }

  private async attach() {
    if (this.attached || this.destroyed || !this.provider) return
    this.attached = true
    await this.opts.attach(this.provider)
    if (this.destroyed) {
      this.opts.detach()
      return
    }
    this.setMode('live')
  }

  private async onSync(synced: boolean) {
    if (!synced || this.destroyed || this.mode === 'fallback') return
    if (this.timer) {
      clearTimeout(this.timer)
      this.timer = null
    }
    if (!this.attached) {
      // A copy from an earlier offline session goes in first; it is
      // sent to the server like any edit.
      const copy = readOfflineState(this.opts.pageId)
      if (copy) Y.applyUpdate(this.opts.doc, copy, OFFLINE_COPY)
      await this.attach()
      // platform/work-offline — keep what the server holds on this
      // device: the page opens (and edits) offline from it next time.
      if (!this.destroyed) storeHeldState(this.opts.pageId, this.opts.doc)
    }
    // Offline edits went over the socket as it reconnected; storing
    // them over REST confirms it and drops the local copy.
    if (this.unconfirmed || readOfflineState(this.opts.pageId)) await this.confirm()
  }

  private async onTimeout() {
    this.timer = null
    if (this.attached || this.destroyed) return
    // No server at all: a copy held from an earlier visit (or one
    // waiting to be sent) opens the page for editing offline. Online
    // with a slow or blocked socket, a held copy may be days old: the
    // fresh body over REST is the better read (fallback).
    const copy = readOfflineState(this.opts.pageId, { includeHeld: servingFromVault() })
    if (copy) {
      Y.applyUpdate(this.opts.doc, copy, OFFLINE_COPY)
      await this.attach()
      return
    }
    this.provider?.destroy()
    this.provider = null
    this.setMode('fallback')
  }

  /**
   * Store everything the editor holds, now. Waits for the connection
   * to settle first. True once the server has it; false when it is
   * kept locally for later (offline), or when this visit is not live
   * (fallback: the body goes through the REST autosave instead).
   */
  async flush(): Promise<boolean> {
    await this.settled
    if (!this.attached || this.destroyed) return false
    return this.confirm()
  }

  /** The tab is going away: last chance for unconfirmed edits. */
  private flushOnHide() {
    if (this.attached && this.unconfirmed) {
      this.storeCopy()
      void this.confirm({ keepalive: true })
    }
  }

  destroy(): void {
    if (this.destroyed) return
    this.destroyed = true
    this.settle()
    if (this.timer) clearTimeout(this.timer)
    this.opts.doc.off('update', this.onDocUpdate)
    if (typeof window !== 'undefined') {
      window.removeEventListener('pagehide', this.onPageHide)
      document.removeEventListener('visibilitychange', this.onHide)
    }
    this.unmarkLive?.()
    // Leaving the page with edits the server has not confirmed (the
    // socket may be dead without knowing it): keep them locally and
    // push them; the copy is dropped once the server has them.
    if (this.attached && this.unconfirmed) {
      this.storeCopy()
      void pushState(this.opts.pageId, this.opts.doc)
    } else {
      if (this.storeTimer) clearTimeout(this.storeTimer)
      if (this.attached && this.online()) storeHeldState(this.opts.pageId, this.opts.doc)
    }
    this.storeTimer = null
    this.provider?.destroy()
    this.provider = null
    if (this.attached) this.opts.detach()
  }
}
