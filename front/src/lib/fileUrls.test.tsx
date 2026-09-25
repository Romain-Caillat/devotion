import { act, renderHook, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const blockFileUrls = vi.fn()
vi.mock('./api', () => ({ blockFileUrls: (id: string) => blockFileUrls(id) }))

import {
  FileScopeProvider,
  rememberUploadedFile,
  resetFileUrlCache,
  useSignedFileUrl,
  useSignedMediaUrl,
} from './fileUrls'

const PAGE = 'page-1'
const A = '11111111-1111-4111-8111-111111111111'
const B = '22222222-2222-4222-8222-222222222222'

function inPage({ children }: { children: ReactNode }) {
  return <FileScopeProvider blockId={PAGE}>{children}</FileScopeProvider>
}

function answer(urls: Record<string, string>, inMs = 15 * 60_000) {
  return { urls, expiresAt: new Date(Date.now() + inMs).toISOString() }
}

beforeEach(() => {
  resetFileUrlCache()
  blockFileUrls.mockReset()
})
afterEach(() => vi.useRealTimers())

describe('useSignedFileUrl', () => {
  it('leaves addresses that are not uploads of this server alone', () => {
    const { result } = renderHook(() => useSignedFileUrl('https://example.com/api/files/' + A), { wrapper: inPage })
    expect(result.current).toBe('https://example.com/api/files/' + A)
    expect(blockFileUrls).not.toHaveBeenCalled()
  })

  it('shows an upload at the address signed for the surrounding page, one request for all its files', async () => {
    blockFileUrls.mockResolvedValue(answer({ [A]: `/api/files/${A}?exp=1&sig=a`, [B]: `/api/files/${B}?exp=1&sig=b` }))
    const { result } = renderHook(
      () => [useSignedFileUrl(`/api/files/${A}`), useSignedFileUrl(`/api/files/${B}`)],
      { wrapper: inPage },
    )
    await waitFor(() => expect(result.current).toEqual([`/api/files/${A}?exp=1&sig=a`, `/api/files/${B}?exp=1&sig=b`]))
    expect(blockFileUrls).toHaveBeenCalledTimes(1)
    expect(blockFileUrls).toHaveBeenCalledWith(PAGE)
  })

  it('renders nothing for a file the page does not reference', async () => {
    blockFileUrls.mockResolvedValue(answer({}))
    const { result } = renderHook(() => useSignedFileUrl(`/api/files/${A}`), { wrapper: inPage })
    await waitFor(() => expect(blockFileUrls).toHaveBeenCalled())
    expect(result.current).toBeUndefined()
  })

  it('gets a new address before the current one expires', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    blockFileUrls
      .mockResolvedValueOnce(answer({ [A]: 'first' }, 2 * 60_000))
      .mockResolvedValueOnce(answer({ [A]: 'second' }))
    const { result } = renderHook(() => useSignedFileUrl(`/api/files/${A}`), { wrapper: inPage })
    await waitFor(() => expect(result.current).toBe('first'))
    await act(async () => {
      await vi.advanceTimersByTimeAsync(61_000)
    })
    await waitFor(() => expect(result.current).toBe('second'))
  })

  it('does not restart a playing video to swap its address, and recovers once the old one fails', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    blockFileUrls
      .mockResolvedValueOnce(answer({ [A]: 'first' }, 2 * 60_000))
      .mockResolvedValueOnce(answer({ [A]: 'second' }))
      .mockResolvedValueOnce(answer({ [A]: 'third' }))
    const { result } = renderHook(() => useSignedMediaUrl<HTMLVideoElement>(`/api/files/${A}`), { wrapper: inPage })
    await waitFor(() => expect(result.current.src).toBe('first'))
    const video = document.createElement('video')
    Object.defineProperty(video, 'paused', { value: false })
    video.currentTime = 42
    result.current.ref.current = video

    await act(async () => {
      await vi.advanceTimersByTimeAsync(61_000)
    })
    expect(blockFileUrls).toHaveBeenCalledTimes(2)
    expect(result.current.src).toBe('first')

    // The kept address expires; the browser reports a load error.
    await act(async () => {
      await vi.advanceTimersByTimeAsync(60_000)
      result.current.onError()
    })
    await waitFor(() => expect(result.current.src).toBe('third'))
  })

  it('shows a fresh upload before the page that holds it is saved', async () => {
    rememberUploadedFile(A, 'from-upload', new Date(Date.now() + 15 * 60_000).toISOString())
    const { result } = renderHook(() => useSignedFileUrl(`/api/files/${A}`), { wrapper: inPage })
    await waitFor(() => expect(result.current).toBe('from-upload'))
    expect(blockFileUrls).not.toHaveBeenCalled()
  })
})
