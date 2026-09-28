/**
 * access/enforce-encryption-tiers — a protected attachment in a page.
 *
 * The page body is ordinary data the server reads, so the file node
 * never carries the real name: it holds the upload's address, the clear
 * hint (or nothing) as its `name`, and the public header of the
 * encryption (`{v, level, alg, kv, iv, preview?}`) needed to open it.
 * Name, type and bytes travel inside the ciphertext.
 */
import { fileUrl, uploadEncryptedFile } from '@/lib/api'
import type { ClearFile, FileEncryption } from '@/lib/crypto/files'
import type { Level } from '@/lib/crypto/keys'
import { openFile, sealFile } from '@/lib/crypto/protect'
import { rememberUploadedFile } from '@/lib/fileUrls'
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
