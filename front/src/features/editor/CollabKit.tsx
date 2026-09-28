'use client'

import * as Y from 'yjs'
import { WebsocketProvider } from 'y-websocket'
import type { Awareness } from 'y-protocols/awareness'
import { YjsPlugin } from '@platejs/yjs/react'
import { registerProviderType } from '@platejs/yjs'
import { currentAccessToken } from '@/lib/api'

/**
 * Plate YjsPlugin wiring for Devotion.
 *
 * We register a custom provider type `'websocket'` that wraps y-websocket and
 * points at our Axum backend's `/api/collab/{pageId}` route. The backend runs
 * `yrs-axum` and speaks the stock y-sync protocol, so this is vanilla Yjs
 * collaboration end-to-end.
 *
 * The server holds the reference copy of the document
 * (editor/anchor-live-editing-server-side). PlateEditor builds the
 * provider itself (`createLiveProvider`), waits for the server's state
 * (`liveSession.ts`), and only then attaches the editor with
 * `yjs.init({ autoConnect: false, value: null })`: the client never
 * seeds a document.
 */

// ----- Custom y-websocket provider wrapper (implements UnifiedProvider) -----

interface WebsocketProviderOptions {
  /** Base WebSocket origin, e.g. ws://localhost:3334 */
  url: string
  /** Room name / path, e.g. `api/collab/{pageId}` */
  room: string
}

interface ConstructorProps {
  options: WebsocketProviderOptions
  awareness: Awareness
  doc: Y.Doc
  onConnect?: () => void
  onDisconnect?: () => void
  onError?: (error: Error) => void
  onSyncChange?: (isSynced: boolean) => void
}

export class DevotionWebsocketProvider {
  public readonly type = 'websocket'
  public readonly awareness: Awareness
  public readonly document: Y.Doc
  private ws: WebsocketProvider

  constructor(props: ConstructorProps) {
    const { awareness, doc, options, onConnect, onDisconnect, onError, onSyncChange } = props
    this.awareness = awareness
    this.document = doc

    // Disable auto-connect so YjsPlugin's explicit connect() call is the trigger.
    // The access token rides the upgrade URL (WebSocket has no header
    // channel). y-websocket rebuilds the URL from `params` on every
    // (re)connect, so a getter keeps it current across refreshes.
    const params = {} as Record<string, string>
    Object.defineProperty(params, 'access_token', {
      enumerable: true,
      get: () => currentAccessToken() ?? '',
    })
    this.ws = new WebsocketProvider(options.url, options.room, doc, {
      connect: false,
      awareness,
      params,
    })

    this.ws.on('status', (event: { status: string }) => {
      if (event.status === 'connected') onConnect?.()
      else if (event.status === 'disconnected') onDisconnect?.()
    })
    this.ws.on('sync', (isSynced: boolean) => {
      onSyncChange?.(isSynced)
    })
    this.ws.on('connection-error', (event: Event) => {
      onError?.(new Error(`WebSocket connection error: ${event.type}`))
    })
  }

  /** y-websocket applies what the server sends with itself as origin. */
  isRemoteOrigin(origin: unknown): boolean {
    return origin === this.ws
  }

  get isConnected(): boolean {
    return this.ws.wsconnected
  }
  get isSynced(): boolean {
    return this.ws.synced
  }

  connect(): void {
    this.ws.connect()
  }
  disconnect(): void {
    this.ws.disconnect()
  }
  destroy(): void {
    this.ws.destroy()
  }
}

// Register once per module load. The registry is module-global in @platejs/yjs.
let registered = false
function ensureRegistered(): void {
  if (registered) return
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  registerProviderType('websocket', DevotionWebsocketProvider as any)
  registered = true
}

/** Build the ws:// URL for our backend based on the current browser origin. */
export function buildCollabUrl(): string {
  if (typeof window === 'undefined') return 'ws://localhost:3334'
  const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:'
  // Vite dev server proxies /api/* to the Axum backend on :3333.
  return `${protocol}//${window.location.host}`
}

ensureRegistered()

/**
 * Plate YjsPlugin entry for DevotionEditorKit. Registered with an empty
 * providers stub — the real config is set per-editor by PlateEditor.tsx via
 * `editor.setOption(YjsPlugin, 'providers', [buildProviderConfig(pageId)])`
 * just before calling `editor.tf.yjs.init()`.
 */
export const CollabKit = [
  YjsPlugin.configure({
    options: {
      providers: [],
      // The name others see next to this caret is the account's, set by
      // PlateEditor once the account is known.
      cursors: {},
    },
  }),
]

/** A connected-on-demand provider for `pageId`, on the editor's own document. */
export function createLiveProvider(
  pageId: string,
  doc: Y.Doc,
  awareness: Awareness,
  callbacks: { onSyncChange: (isSynced: boolean) => void },
): DevotionWebsocketProvider {
  return new DevotionWebsocketProvider({
    options: buildProviderConfig(pageId).options,
    awareness,
    doc,
    onSyncChange: callbacks.onSyncChange,
  })
}

/** Build the provider config object passed to YjsPlugin for a given page. */
export function buildProviderConfig(pageId: string) {
  return {
    type: 'websocket' as const,
    options: {
      url: buildCollabUrl(),
      room: `api/collab/${pageId}`,
    },
  }
}

export { YjsPlugin }
