/**
 * access/enforce-encryption-tiers — "Protéger ce fichier…" on a file
 * already attached in clear: asked first, then downloaded, encrypted on
 * this device (real WebCrypto), sent back encrypted, and swapped in the
 * page by the server; the block menu offers it on readable files only.
 */
import { useEffect } from 'react'
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { MemoryRouter, Route, Routes } from 'react-router'
import { BlockSelectionPlugin } from '@platejs/selection/react'
import type { PlateEditor } from 'platejs/react'
import { Plate, PlateContent, usePlateEditor } from 'platejs/react'
import { ApiError } from '@/lib/api'
import { unlockSession } from '@/lib/crypto/session'

const OLD = '11111111-2222-3333-4444-555555555555'
const NEW = '99999999-8888-7777-6666-555555555555'
const REAL_NAME = 'passeport-romain.pdf'
const READABLE = '%PDF-1.7 numero 12AB34567'

const mocks = vi.hoisted(() => ({
  checkFileProtection: vi.fn(),
  protectAttachedFile: vi.fn(),
  uploadEncryptedFile: vi.fn(),
  blockFileUrls: vi.fn(),
  unlockWithPasskey: vi.fn(),
  calls: [] as string[],
  toast: { error: vi.fn(), success: vi.fn(), message: vi.fn() },
}))
vi.mock('@/lib/api', async (orig) => ({
  ...(await orig<typeof import('@/lib/api')>()),
  checkFileProtection: mocks.checkFileProtection,
  protectAttachedFile: mocks.protectAttachedFile,
  uploadEncryptedFile: mocks.uploadEncryptedFile,
  blockFileUrls: mocks.blockFileUrls,
  listKeyCopies: vi.fn().mockResolvedValue([{ level: 'secret', keyVersion: 1, wrapper: 'passkey', credentialId: 'c' }]),
}))
vi.mock('@/lib/crypto/unlock', async (orig) => ({
  ...(await orig<typeof import('@/lib/crypto/unlock')>()),
  unlockWithPasskey: mocks.unlockWithPasskey,
}))
vi.mock('sonner', () => ({ toast: mocks.toast }))

import { BasicBlocksKit } from '@/components/editor/plugins/basic-blocks-kit'
import { BlockMenuKit } from '@/components/editor/plugins/block-menu-kit'
import { DndKit } from '@/components/editor/plugins/dnd-kit'
import { LinkPlugin } from '@platejs/link/react'
import { MediaKit } from '@/components/editor/plugins/media-kit'
import { swapInProtectedFile } from '@/components/ui/block-context-menu'
import { resetFileUrlCache } from '@/lib/fileUrls'
import { fetchProtectedFile, protectAttachedFile } from './fileProtection'
import { ProtectAttachedFileDialog } from './ProtectAttachedFileDialog'

const header = { v: 1, level: 'secret', alg: 'A256GCM', kv: 1, iv: 'AAECAwQFBgcICQoL', preview: 'exp. 2031' }

beforeEach(() => {
  unlockSession.lockAll()
  resetFileUrlCache()
  mocks.calls.length = 0
  mocks.checkFileProtection.mockReset().mockImplementation(async () => {
    mocks.calls.push('check')
    return { allowed: true }
  })
  mocks.blockFileUrls.mockReset().mockResolvedValue({
    urls: { [OLD]: `/api/files/${OLD}?exp=1&sig=x` },
    expiresAt: new Date(Date.now() + 600_000).toISOString(),
  })
  mocks.unlockWithPasskey.mockReset().mockImplementation(async () => {
    mocks.calls.push('unlock')
    await unlockSession.unlock('secret', new Uint8Array(32).fill(4), 1)
  })
  mocks.uploadEncryptedFile.mockReset().mockImplementation(async (_ct: Uint8Array, enc: object) => {
    mocks.calls.push('upload')
    return {
      id: NEW,
      signedUrl: `/api/files/${NEW}?exp=1&sig=y`,
      signedUrlExpiresAt: new Date(Date.now() + 600_000).toISOString(),
      encryption: enc,
    }
  })
  mocks.protectAttachedFile.mockReset().mockImplementation(async () => {
    mocks.calls.push('swap')
    return { id: 'page-1' }
  })
  Object.values(mocks.toast).forEach((f) => f.mockReset())
  vi.stubGlobal(
    'fetch',
    vi.fn().mockImplementation(async () => {
      mocks.calls.push('download')
      return new Response(READABLE, { headers: { 'content-type': 'application/pdf' } })
    }),
  )
})
afterEach(() => {
  unlockSession.lockAll()
  vi.unstubAllGlobals()
})

describe('protectAttachedFile', () => {
  it('asks first, unlocks, then downloads, encrypts here, uploads ciphertext only and has the page swap it', async () => {
    const node = await protectAttachedFile('page-1', { url: `/api/files/${OLD}`, name: REAL_NAME }, 'secret', 'exp. 2031')

    expect(mocks.calls).toEqual(['check', 'unlock', 'download', 'upload', 'swap'])
    // The readable download never lands in the HTTP cache.
    expect(vi.mocked(fetch).mock.calls[0][1]).toMatchObject({ cache: 'no-store' })
    expect(mocks.protectAttachedFile).toHaveBeenCalledWith('page-1', OLD, NEW)
    const [ciphertext, encryption] = mocks.uploadEncryptedFile.mock.calls[0] as [Uint8Array, object]
    expect(new TextDecoder().decode(ciphertext)).not.toContain('12AB34567')
    expect(JSON.stringify(encryption)).not.toContain('passeport')
    expect(node).toMatchObject({ type: 'file', url: `/api/files/${NEW}`, name: 'exp. 2031', isUpload: true })
    expect(JSON.stringify(node)).not.toContain('passeport')

    // The ciphertext opens back to the real name, type and bytes.
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(new Uint8Array(ciphertext))))
    const opened = await fetchProtectedFile('/signed', node.encryption)
    expect(opened.name).toBe(REAL_NAME)
    expect(opened.type).toBe('application/pdf')
    expect(new TextDecoder().decode(opened.bytes)).toBe(READABLE)
  })

  it('a file attached somewhere else too is refused before any gesture or upload', async () => {
    mocks.checkFileProtection.mockRejectedValue(new ApiError('attached elsewhere', 'FILE_USED_ELSEWHERE'))
    await expect(
      protectAttachedFile('page-1', { url: `/api/files/${OLD}`, name: REAL_NAME }, 'secret', undefined),
    ).rejects.toMatchObject({ code: 'FILE_USED_ELSEWHERE' })
    expect(mocks.unlockWithPasskey).not.toHaveBeenCalled()
    expect(mocks.uploadEncryptedFile).not.toHaveBeenCalled()
    expect(mocks.protectAttachedFile).not.toHaveBeenCalled()
  })
})

describe('the dialog', () => {
  it('says the readable copy is erased but stays in backups, and shows a refusal readably', async () => {
    mocks.checkFileProtection.mockRejectedValue(new ApiError('attached elsewhere', 'FILE_USED_ELSEWHERE'))
    const onProtected = vi.fn()
    render(
      <ProtectAttachedFileDialog
        open
        onOpenChange={vi.fn()}
        pageId="page-1"
        node={{ url: `/api/files/${OLD}`, name: REAL_NAME }}
        onProtected={onProtected}
      />,
    )
    expect(screen.getByText(/Backups already made keep it until they expire/)).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Encrypt and protect' }))
    expect(await screen.findByRole('alert')).toHaveTextContent(/attached somewhere else too/)
    expect(onProtected).not.toHaveBeenCalled()
  })
})

describe('in the editor', () => {
  const harness: { editor: PlateEditor | null } = { editor: null }
  const editor = () => harness.editor!
  beforeEach(() => {
    harness.editor = null
  })

  function Harness({ value }: { value: unknown[] }) {
    const plate = usePlateEditor({ plugins: [...BasicBlocksKit, LinkPlugin, ...MediaKit, ...BlockMenuKit, ...DndKit], value: value as never })
    useEffect(() => {
      harness.editor = plate
    }, [plate])
    return (
      <Plate editor={plate}>
        <PlateContent />
      </Plate>
    )
  }

  function renderPage(value: unknown[]) {
    return render(
      <MemoryRouter initialEntries={['/page/page-1']}>
        <Routes>
          <Route path="/page/:id" element={<Harness value={value} />} />
        </Routes>
      </MemoryRouter>,
    )
  }

  const fileBlock = (extra: Record<string, unknown> = {}) => ({
    id: 'f1',
    type: 'file',
    url: `/api/files/${OLD}`,
    name: REAL_NAME,
    isUpload: true,
    children: [{ text: '' }],
    ...extra,
  })

  async function menuOn(id: string) {
    act(() => editor().setOption(BlockSelectionPlugin, 'selectedIds', new Set([id])))
    fireEvent.contextMenu(screen.getByText('Intro'))
    act(() => editor().setOption(BlockSelectionPlugin, 'selectedIds', new Set([id])))
    return screen.findByRole('menu')
  }

  it('the block menu offers "Protect this file…" on a readable file only', async () => {
    renderPage([{ id: 'p1', type: 'p', children: [{ text: 'Intro' }] }, fileBlock()])
    await menuOn('f1')
    expect(await screen.findByRole('menuitem', { name: 'Protect this file…' })).toBeInTheDocument()
  })

  it('no offer on a file already protected', async () => {
    renderPage([{ id: 'p1', type: 'p', children: [{ text: 'Intro' }] }, fileBlock({ encryption: header, name: 'exp. 2031' })])
    await menuOn('f1')
    await screen.findByRole('menuitem', { name: 'Turn into' })
    expect(screen.queryByRole('menuitem', { name: 'Protect this file…' })).toBeNull()
  })

  it('the swap changes the node in place: the hint as name, no stale attribute, a single node', async () => {
    renderPage([{ id: 'p1', type: 'p', children: [{ text: 'Intro' }] }, fileBlock({ caption: [{ text: 'Passport of Romain' }] })])
    await waitFor(() => expect(harness.editor).not.toBeNull())
    act(() =>
      swapInProtectedFile(editor(), `/api/files/${OLD}`, {
        type: 'file',
        url: `/api/files/${NEW}`,
        name: 'exp. 2031',
        encryption: header as never,
        isUpload: true,
        children: [{ text: '' }],
      }),
    )
    expect(editor().children[0]).toMatchObject({ id: 'p1' })
    const files = editor().children.filter((n) => (n as { type?: string }).type === 'file')
    expect(files).toHaveLength(1)
    expect(files[0]).toEqual({
      id: 'f1',
      type: 'file',
      url: `/api/files/${NEW}`,
      name: 'exp. 2031',
      encryption: header,
      isUpload: true,
      children: [{ text: '' }],
    })
  })

  it('a link in the text to the same upload keeps its words and becomes no file block', async () => {
    renderPage([
      {
        id: 'p1',
        type: 'p',
        children: [
          { text: 'Intro, see ' },
          { type: 'a', url: `/api/files/${OLD}?exp=1&sig=x`, children: [{ text: 'the scan' }] },
          { text: ' below' },
        ],
      },
      fileBlock(),
    ])
    await waitFor(() => expect(harness.editor).not.toBeNull())
    act(() =>
      swapInProtectedFile(editor(), `/api/files/${OLD}`, {
        type: 'file',
        url: `/api/files/${NEW}`,
        name: 'exp. 2031',
        encryption: header as never,
        isUpload: true,
        children: [{ text: '' }],
      }),
    )
    const [para, file] = editor().children as Array<{ type?: string; url?: string; children: unknown[] }>
    expect(para.type).toBe('p')
    expect(JSON.stringify(para)).not.toContain(OLD)
    expect(para.children.every((c) => typeof (c as { text?: unknown }).text === 'string')).toBe(true)
    expect(editor().api.string([0])).toBe('Intro, see the scan below')
    expect(file).toMatchObject({ type: 'file', url: `/api/files/${NEW}` })
    expect(editor().children).toHaveLength(2)
  })
})
