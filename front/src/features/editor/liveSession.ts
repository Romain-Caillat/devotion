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
 */
import * as Y from 'yjs'
import { pushState, readOfflineState, storeOfflineState } from '@/lib/liveBody'

export type LiveMode = 'connecting' | 'live' | 'fallback'

export interface LiveProvider {
  readonly isConnected: boolean
  readonly isSynced: boolean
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

export class LiveSession {
  private readonly opts: LiveSessionOptions
  private provider: LiveProvider | null = null
  private mode: LiveMode = 'connecting'
  private attached = false
  private destroyed = false
  private timer: ReturnType<typeof setTimeout> | null = null
  private readonly onDocUpdate = () => {
    // What is typed while the server cannot hear it is kept locally.
    if (this.attached && !this.online()) storeOfflineState(this.opts.pageId, this.opts.doc)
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

  start(): void {
    const { doc, createProvider, connectTimeoutMs = 5_000 } = this.opts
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
    }
    // Offline edits went over the socket as it reconnected; storing
    // them over REST confirms it and drops the local copy.
    if (readOfflineState(this.opts.pageId)) await pushState(this.opts.pageId, this.opts.doc)
  }

  private async onTimeout() {
    this.timer = null
    if (this.attached || this.destroyed) return
    const copy = readOfflineState(this.opts.pageId)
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
   * Store everything the editor holds, now. True once the server has
   * it; false when it is kept locally for later (offline).
   */
  async flush(): Promise<boolean> {
    if (!this.attached) return true
    return pushState(this.opts.pageId, this.opts.doc)
  }

  /** The tab is going away: last chance for what is only local. */
  private flushOnHide() {
    if (this.attached && readOfflineState(this.opts.pageId)) {
      storeOfflineState(this.opts.pageId, this.opts.doc)
      void pushState(this.opts.pageId, this.opts.doc, { keepalive: true })
    }
  }

  destroy(): void {
    if (this.destroyed) return
    this.destroyed = true
    if (this.timer) clearTimeout(this.timer)
    this.opts.doc.off('update', this.onDocUpdate)
    if (typeof window !== 'undefined') {
      window.removeEventListener('pagehide', this.onPageHide)
      document.removeEventListener('visibilitychange', this.onHide)
    }
    // Still offline: keep the copy for the next visit.
    if (this.attached && !this.online() && readOfflineState(this.opts.pageId)) {
      storeOfflineState(this.opts.pageId, this.opts.doc)
    }
    this.provider?.destroy()
    this.provider = null
    if (this.attached) this.opts.detach()
  }
}

