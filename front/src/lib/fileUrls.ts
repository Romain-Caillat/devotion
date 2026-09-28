import {
  createContext,
  createElement,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from 'react'
import { blockFileUrls } from './api'
import { publicOrigin, resolveServerUrl } from './serverOrigin'

/**
 * access/sign-file-urls — uploads are served only at short-lived signed
 * addresses. Stored content keeps the canonical `/api/files/{id}`; the
 * signed address is resolved at render time, per block (a caller gets
 * addresses only for files a block they can read references), and
 * refreshed before it expires. Never write a signed address back into
 * content: it stops working after fifteen minutes.
 */

const FILE_PATH = /\/api\/files\/([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})(?:[?#/]|$)/i

/** Refresh this long before the server-side expiry. */
const REFRESH_MARGIN_MS = 60_000
/** A file a block does not (yet) reference: a peer's insert not saved yet. */
const RETRY_DELAY_MS = 3_000
const MAX_RETRIES = 3

/** The upload id of a `/api/files/{id}` address, or null. */
export function fileIdFromUrl(url: string | null | undefined): string | null {
  if (!url) return null
  // Only this server's uploads: relative, or absolute on this origin
  // (the configured server's, in the installed app).
  if (!url.startsWith('/api/files/') && !url.startsWith(`${publicOrigin()}/api/files/`)) {
    return null
  }
  const m = FILE_PATH.exec(url)
  return m ? m[1].toLowerCase() : null
}

interface Signed {
  url: string
  expiresAt: number
}

/** Addresses handed out with an upload, before any block references it. */
const uploaded = new Map<string, Signed>()
const byBlock = new Map<string, { urls: Record<string, string>; expiresAt: number }>()
const inflight = new Map<string, Promise<void>>()

function fresh(expiresAt: number): boolean {
  return expiresAt - REFRESH_MARGIN_MS > Date.now()
}

/** Remember the address the upload response carried. */
export function rememberUploadedFile(id: string, url: string, expiresAt: string): void {
  uploaded.set(id.toLowerCase(), { url: resolveServerUrl(url), expiresAt: Date.parse(expiresAt) })
}

function fetchBlock(blockId: string): Promise<void> {
  let p = inflight.get(blockId)
  if (!p) {
    p = blockFileUrls(blockId)
      .then((res) => {
        const urls: Record<string, string> = {}
        for (const [id, url] of Object.entries(res.urls)) urls[id.toLowerCase()] = resolveServerUrl(url)
        byBlock.set(blockId, { urls, expiresAt: Date.parse(res.expiresAt) })
      })
      .finally(() => inflight.delete(blockId))
    inflight.set(blockId, p)
  }
  return p
}

/**
 * The signed address of `fileId` as referenced by `blockId`, or null
 * when the block does not reference it (or cannot be read).
 */
export async function resolveSignedFileUrl(blockId: string | null, fileId: string): Promise<Signed | null> {
  const own = uploaded.get(fileId)
  if (own && fresh(own.expiresAt)) return own
  if (!blockId) return null
  const cached = byBlock.get(blockId)
  if (!cached || !fresh(cached.expiresAt) || !(fileId in cached.urls)) {
    try {
      await fetchBlock(blockId)
    } catch {
      return null
    }
  }
  const now = byBlock.get(blockId)
  const url = now?.urls[fileId]
  return url && now ? { url, expiresAt: now.expiresAt } : null
}

/** Test seam: forget every address. */
export function resetFileUrlCache(): void {
  uploaded.clear()
  byBlock.clear()
  inflight.clear()
}

const FileScope = createContext<string | null>(null)

/** The block whose content renders below: its readers get its files. */
export function FileScopeProvider({ blockId, children }: { blockId: string; children: ReactNode }) {
  return createElement(FileScope.Provider, { value: blockId }, children)
}

function useSigned(
  url: string | null | undefined,
  blockId: string | undefined,
  media: RefObject<HTMLMediaElement | null> | undefined,
): { src: string | undefined; refresh: () => void } {
  const scope = useContext(FileScope)
  const block = blockId ?? scope
  const fileId = fileIdFromUrl(url)
  const [signed, setSigned] = useState<{ key: string; url: string } | null>(null)
  const key = `${block ?? ''}:${fileId ?? ''}`
  const refreshRef = useRef<() => void>(() => {})

  useEffect(() => {
    if (!fileId) return
    let cancelled = false
    let shown = false
    /** Expiry of the address currently in `src` (0: none yet). */
    let shownExpiresAt = 0
    let timer: ReturnType<typeof setTimeout> | undefined
    let resumeAt: number | null = null
    const show = (next: string, expiresAt: number, force: boolean) => {
      const el = media?.current
      // Swapping a started media element's `src` restarts it: keep the
      // current address until it fails to load (see refresh below).
      if (!force && shown && el && (el.currentTime > 0 || !el.paused)) return
      if (el && resumeAt !== null) {
        const at = resumeAt
        resumeAt = null
        el.addEventListener(
          'loadedmetadata',
          () => {
            el.currentTime = at
            void el.play?.()?.catch(() => {})
          },
          { once: true },
        )
      }
      shown = true
      shownExpiresAt = expiresAt
      setSigned({ key, url: next })
    }
    const run = async (attempt: number, force = false) => {
      const got = await resolveSignedFileUrl(block, fileId)
      if (cancelled) return
      if (got) {
        show(got.url, got.expiresAt, force)
        const wait = Math.max(got.expiresAt - REFRESH_MARGIN_MS - Date.now(), 1_000)
        timer = setTimeout(() => void run(0), wait)
      } else if (attempt < MAX_RETRIES) {
        // Drop the cached answer: the next try asks the server again.
        if (block) byBlock.delete(block)
        timer = setTimeout(() => void run(attempt + 1), RETRY_DELAY_MS)
      }
    }
    refreshRef.current = () => {
      // Only a stale address earns a new one: a file that fails to load
      // on a fresh address would otherwise loop.
      if (cancelled || shownExpiresAt - REFRESH_MARGIN_MS > Date.now()) return
      uploaded.delete(fileId)
      if (block) byBlock.delete(block)
      if (timer) clearTimeout(timer)
      // Pick up where playback was once the new address has loaded.
      const el = media?.current
      if (el && el.currentTime > 0) resumeAt = el.currentTime
      void run(MAX_RETRIES, true)
    }
    void run(0)
    return () => {
      cancelled = true
      if (timer) clearTimeout(timer)
      refreshRef.current = () => {}
    }
  }, [key, block, fileId, media])

  const refresh = useCallback(() => refreshRef.current(), [])
  if (!fileId) return { src: url ?? undefined, refresh }
  return { src: signed?.key === key ? signed.url : undefined, refresh }
}

/**
 * What to put in `src` / `href` for `url`. Anything that is not an
 * upload passes through unchanged; an upload resolves to its signed
 * address (undefined while it loads or when access is refused).
 * `blockId` defaults to the surrounding `FileScopeProvider`.
 */
export function useSignedFileUrl(url: string | null | undefined, blockId?: string): string | undefined {
  return useSigned(url, blockId, undefined).src
}

/**
 * Same for an `<audio>` / `<video>`: swapping a media element's `src`
 * restarts it, so a refreshed address waits until playback pauses or
 * ends, and a load error (play pressed after the address expired) asks
 * for a fresh one. Spread `ref` and `onError` on the element.
 */
export function useSignedMediaUrl<E extends HTMLMediaElement>(url: string | null | undefined) {
  const ref = useRef<E | null>(null)
  const { src, refresh } = useSigned(url, undefined, ref)
  return { src, ref, onError: refresh }
}
