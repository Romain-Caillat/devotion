import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { unlockSession } from '@/lib/crypto/session'

const mocks = vi.hoisted(() => ({
  uploadEncryptedFile: vi.fn(),
  unlockWithPasskey: vi.fn(),
}))
vi.mock('@/lib/api', async (orig) => ({
  ...(await orig<typeof import('@/lib/api')>()),
  uploadEncryptedFile: mocks.uploadEncryptedFile,
  listKeyCopies: vi.fn().mockResolvedValue([{ level: 'secret', keyVersion: 1, wrapper: 'passkey', credentialId: 'c' }]),
}))
vi.mock('@/lib/crypto/unlock', async (orig) => ({
  ...(await orig<typeof import('@/lib/crypto/unlock')>()),
  unlockWithPasskey: mocks.unlockWithPasskey,
}))

import { fetchProtectedFile, previewKind, uploadProtectedFile } from './fileProtection'

const REAL_NAME = 'passeport-romain.pdf'
const BODY = '%PDF-1.7 numero 12AB34567'

beforeEach(() => {
  unlockSession.lockAll()
  mocks.unlockWithPasskey.mockReset().mockImplementation(async () => {
    await unlockSession.unlock('secret', new Uint8Array(32).fill(5), 1)
  })
  mocks.uploadEncryptedFile.mockReset().mockResolvedValue({
    id: '11111111-2222-3333-4444-555555555555',
    signedUrl: '/api/files/11111111-2222-3333-4444-555555555555?exp=1&sig=x',
    signedUrlExpiresAt: new Date(Date.now() + 600_000).toISOString(),
  })
})
afterEach(() => {
  unlockSession.lockAll()
  vi.unstubAllGlobals()
})

describe('protected attachments', () => {
  it('uploads ciphertext only, and the page node carries the hint, not the name', async () => {
    const file = new File([BODY], REAL_NAME, { type: 'application/pdf' })
    const node = await uploadProtectedFile(file, 'secret', 'exp. 2031', 'file')

    const [ciphertext, encryption] = mocks.uploadEncryptedFile.mock.calls[0] as [Uint8Array, object]
    expect(new TextDecoder().decode(ciphertext)).not.toContain('12AB34567')
    expect(JSON.stringify(encryption)).not.toContain('passeport')
    expect(node.name).toBe('exp. 2031')
    expect(JSON.stringify(node)).not.toContain('passeport')

    // Opening it gives back the real name, type and bytes.
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(new Uint8Array(ciphertext))))
    const opened = await fetchProtectedFile('/signed', node.encryption)
    expect(opened.name).toBe(REAL_NAME)
    expect(opened.type).toBe('application/pdf')
    expect(new TextDecoder().decode(opened.bytes)).toBe(BODY)
  })

  it('previews images and PDFs only, never a type that could run script here', () => {
    expect(previewKind('image/png')).toBe('image')
    expect(previewKind('application/pdf')).toBe('pdf')
    expect(previewKind('image/svg+xml')).toBeNull()
    expect(previewKind('text/html')).toBeNull()
  })
})
