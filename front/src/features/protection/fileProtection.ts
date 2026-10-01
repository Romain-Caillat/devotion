/**
 * access/enforce-encryption-tiers — a protected attachment in a page.
 *
 * The page body is ordinary data the server reads, so the file node
 * never carries the real name: it holds the upload's address, the clear
 * hint (or nothing) as its `name`, and the public header of the
 * encryption (`{v, level, alg, kv, iv, preview?}`) needed to open it.
 * Name, type and bytes travel inside the ciphertext.
 */
import { checkFileProtection, fileUrl, protectAttachedFile as swapAttachedFile, uploadEncryptedFile } from '@/lib/api'
import type { ClearFile, FileEncryption } from '@/lib/crypto/files'
import type { Level } from '@/lib/crypto/keys'
import { ensureUnlocked, openFile, sealFile } from '@/lib/crypto/protect'
import { fileIdFromUrl, rememberUploadedFile, resolveSignedFileUrl } from '@/lib/fileUrls'
import { resolveServerUrl } from '@/lib/serverOrigin'

export interface ProtectedFileNode {
  [key: string]: unknown
  type: string
  url: string
  /** The clear hint, never the file's name. */
  name: string
  encryption: FileEncryption
  isUpload: true
  children: [{ text: '' }]
}

/** Encrypt `file` on this device, upload the ciphertext, and return the
 *  node to insert. */
export async function uploadProtectedFile(
  file: File,
  level: Level,
  preview: string | undefined,
  nodeType: string,
): Promise<ProtectedFileNode> {
  const bytes = new Uint8Array(await file.arrayBuffer())
  const { encryption, ciphertext } = await sealFile(
    level,
    { name: file.name, type: file.type || 'application/octet-stream', bytes },
    preview || undefined,
  )
  bytes.fill(0)
  const meta = await uploadEncryptedFile(ciphertext, encryption)
  rememberUploadedFile(meta.id, meta.signedUrl, meta.signedUrlExpiresAt)
  return {
    type: nodeType,
    url: fileUrl(meta.id),
    name: preview ?? '',
    encryption: (meta.encryption as FileEncryption | undefined) ?? encryption,
    isUpload: true,
    children: [{ text: '' }],
  }
}

/** The name a download is served under (`filename*=UTF-8''…`, else the
 *  quoted one), for a node that carries none (an image). */
function filenameOf(disposition: string | null): string | null {
  if (!disposition) return null
  const encoded = /filename\*=UTF-8''([^;]+)/i.exec(disposition)
  if (encoded) {
    try {
      return decodeURIComponent(encoded[1])
    } catch {
      // fall through to the plain form
    }
  }
  return /filename="([^"]*)"/i.exec(disposition)?.[1] || null
}

/** A file block whose upload is readable: it can be protected. */
export function attachedReadableFile(node: { url?: unknown; encryption?: unknown }): string | null {
  if (node.encryption || typeof node.url !== 'string') return null
  return fileIdFromUrl(node.url)
}

/**
 * access/enforce-encryption-tiers — "Protéger ce fichier…" on a file
 * already attached in clear to `pageId`'s body.
 *
 * Asks the server first (a file attached anywhere else too is refused
 * before any gesture or upload), then downloads the readable file,
 * encrypts it here (its real name and type inside the ciphertext),
 * uploads the ciphertext, and has the server swap the page's node and
 * erase the readable copy (history, trash, a document capture's
 * original). Returns the node now in the page.
 */
export async function protectAttachedFile(
  pageId: string,
  node: { url: string; name?: unknown },
  level: Level,
  preview: string | undefined,
): Promise<ProtectedFileNode> {
  const fileId = fileIdFromUrl(node.url)
  if (!fileId) throw new Error('not an upload of this server')
  await checkFileProtection(pageId, fileId)
  // The passkey prompt comes before the download: a browser may refuse
  // it once the click that asked for it is too far behind.
  await ensureUnlocked(level, { create: true })
  const signed = await resolveSignedFileUrl(pageId, fileId)
  if (!signed) throw new Error('readable file: no address')
  // Never into the HTTP cache: the server serves it cacheable for the
  // life of its address, and once protected no readable copy may stay
  // on this device either. (A preview shown earlier from the same
  // address may already sit there: not reachable from here.)
  const res = await fetch(resolveServerUrl(signed.url), { credentials: 'same-origin', cache: 'no-store' })
  if (!res.ok) throw new Error(`readable file: HTTP ${res.status}`)
  const bytes = new Uint8Array(await res.arrayBuffer())
  const name =
    (typeof node.name === 'string' && node.name) || filenameOf(res.headers.get('content-disposition')) || 'file'
  const type = res.headers.get('content-type')?.split(';')[0].trim() || 'application/octet-stream'
  let sealed: Awaited<ReturnType<typeof sealFile>>
  try {
    sealed = await sealFile(level, { name, type, bytes }, preview || undefined)
  } finally {
    bytes.fill(0)
  }
  const meta = await uploadEncryptedFile(sealed.ciphertext, sealed.encryption)
  rememberUploadedFile(meta.id, meta.signedUrl, meta.signedUrlExpiresAt)
  await swapAttachedFile(pageId, fileId, meta.id)
  return {
    type: 'file',
    url: fileUrl(meta.id),
    name: preview ?? '',
    encryption: (meta.encryption as FileEncryption | undefined) ?? sealed.encryption,
    isUpload: true,
    children: [{ text: '' }],
  }
}

/** Fetch the ciphertext at its signed address and open it. */
export async function fetchProtectedFile(signedUrl: string, encryption: FileEncryption): Promise<ClearFile> {
  const res = await fetch(resolveServerUrl(signedUrl), { credentials: 'same-origin' })
  if (!res.ok) throw new Error(`protected file: HTTP ${res.status}`)
  return openFile(encryption, new Uint8Array(await res.arrayBuffer()))
}

/** Hand the opened file to the browser as a download under its real
 *  name. Typed as plain bytes, so the page never renders it. */
export function saveClearFile(file: ClearFile): void {
  const url = URL.createObjectURL(new Blob([new Uint8Array(file.bytes)], { type: 'application/octet-stream' }))
  const a = document.createElement('a')
  a.href = url
  a.download = file.name || 'download'
  document.body.appendChild(a)
  a.click()
  a.remove()
  setTimeout(() => URL.revokeObjectURL(url), 30_000)
}

/** What can be previewed in the page: images and PDFs, nothing that
 *  could run script in this origin. */
export function previewKind(type: string): 'image' | 'pdf' | null {
  if (/^image\/(png|jpe?g|gif|webp|avif|bmp)$/i.test(type)) return 'image'
  if (type.toLowerCase() === 'application/pdf') return 'pdf'
  return null
}
