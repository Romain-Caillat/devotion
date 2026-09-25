import { createContext, createElement, useContext, useEffect, useState, type ReactNode } from 'react'
import { blockFileUrls } from './api'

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
  // Only this server's uploads: relative, or absolute on this origin.
  if (!url.startsWith('/api/files/') && !url.startsWith(`${window.location.origin}/api/files/`)) {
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
  uploaded.set(id.toLowerCase(), { url, expiresAt: Date.parse(expiresAt) })
}

function fetchBlock(blockId: string): Promise<void> {
  let p = inflight.get(blockId)
  if (!p) {
    p = blockFileUrls(blockId)
      .then((res) => {
        const urls: Record<string, string> = {}
        for (const [id, url] of Object.entries(res.urls)) urls[id.toLowerCase()] = url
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

/**
 * What to put in `src` / `href` for `url`. Anything that is not an
 * upload passes through unchanged; an upload resolves to its signed
 * address (undefined while it loads or when access is refused).
 * `blockId` defaults to the surrounding `FileScopeProvider`.
 */
export function useSignedFileUrl(url: string | null | undefined, blockId?: string): string | undefined {
  const scope = useContext(FileScope)
  const block = blockId ?? scope
  const fileId = fileIdFromUrl(url)
  const [signed, setSigned] = useState<{ key: string; url: string } | null>(null)
  const key = `${block ?? ''}:${fileId ?? ''}`

  useEffect(() => {
    if (!fileId) return
    let cancelled = false
    let timer: ReturnType<typeof setTimeout> | undefined
    const run = async (attempt: number) => {
      const got = await resolveSignedFileUrl(block, fileId)
      if (cancelled) return
      if (got) {
        setSigned({ key, url: got.url })
        const wait = Math.max(got.expiresAt - REFRESH_MARGIN_MS - Date.now(), 1_000)
        timer = setTimeout(() => void run(0), wait)
      } else if (attempt < MAX_RETRIES) {
        // Drop the cached answer: the next try asks the server again.
        if (block) byBlock.delete(block)
        timer = setTimeout(() => void run(attempt + 1), RETRY_DELAY_MS)
      }
    }
    void run(0)
    return () => {
      cancelled = true
      if (timer) clearTimeout(timer)
    }
  }, [key, block, fileId])

  if (!fileId) return url ?? undefined
  return signed?.key === key ? signed.url : undefined
}
