import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ApiError, apiRequest } from './api'
import {
  createMailbox,
  deleteMailbox,
  getMail,
  guessMailbox,
  listMails,
  isAlreadyAdded,
  mailErrorCode,
  syncMailbox,
  testMailbox,
} from './mail'

vi.mock('./api', async (importOriginal) => ({
  ApiError: (await importOriginal<typeof import('./api')>()).ApiError,
  apiRequest: vi.fn(),
}))

const INPUT = {
  address: 'me@gmail.com',
  username: 'me@gmail.com',
  password: 'abcd efgh ijkl mnop',
  host: 'imap.gmail.com',
  port: 993,
}

describe('mail client', () => {
  beforeEach(() => {
    vi.mocked(apiRequest).mockReset()
    vi.mocked(apiRequest).mockResolvedValue(undefined)
  })

  it('sends the address and the password in a body, never in the request address', async () => {
    await guessMailbox('me@gmail.com')
    await testMailbox(INPUT)
    await createMailbox(INPUT)
    const calls = vi.mocked(apiRequest).mock.calls
    expect(calls.map(([url]) => url)).toEqual(['/mailboxes/guess', '/mailboxes/test', '/mailboxes'])
    for (const [url, options] of calls) {
      expect(url).not.toContain('me@gmail.com')
      expect(url).not.toContain('abcd')
      expect(options?.method).toBe('POST')
    }
    expect(calls[0][1]?.body).toEqual({ address: 'me@gmail.com' })
    expect(calls[1][1]?.body).toEqual(INPUT)
    expect(calls[2][1]?.body).toEqual(INPUT)
  })

  it('lists mails newest first by folder, mailbox and resume point', async () => {
    await listMails({ folder: 'inbox' })
    await listMails({ mailboxId: 'mb1', folder: 'sent', before: '2026-09-30T10:00:00Z', limit: 500 })
    const urls = vi.mocked(apiRequest).mock.calls.map(([url]) => url)
    expect(urls[0]).toBe('/mails?folder=inbox&limit=50')
    const second = new URL(urls[1], 'http://x')
    expect(second.pathname).toBe('/mails')
    expect(Object.fromEntries(second.searchParams)).toEqual({
      mailbox_id: 'mb1',
      folder: 'sent',
      before: '2026-09-30T10:00:00Z',
      // The server hands out at most 100 a page.
      limit: '100',
    })
  })

  it('reaches one mailbox or one mail by its id', async () => {
    await syncMailbox('mb1')
    await deleteMailbox('mb1')
    await getMail('m1')
    expect(vi.mocked(apiRequest).mock.calls).toEqual([
      ['/mailboxes/mb1/sync', { method: 'POST' }],
      ['/mailboxes/mb1', { method: 'DELETE' }],
      ['/mails/m1'],
    ])
  })

  it('finds the reason of a refusal wherever the server put it', () => {
    expect(mailErrorCode(new ApiError('x', 'auth_failed', undefined, 400))).toBe('auth_failed')
    expect(mailErrorCode(new ApiError('x', 'MAILBOX_UNREACHABLE', undefined, 400))).toBe('unreachable')
    expect(
      mailErrorCode(
        new ApiError('x', 'VALIDATION_ERROR', undefined, 400, undefined, { code: 'private_address' }),
      ),
    ).toBe('private_address')
    expect(mailErrorCode(new ApiError('x', 'VALIDATION_ERROR', undefined, 400))).toBeNull()
    expect(mailErrorCode(new Error('auth_failed'))).toBeNull()
  })

  it('reads the refusal the server actually sends, and tells a duplicate apart', () => {
    // The server's shape: `MAILBOX_<CODE>`, the contract's code in `params.error`.
    const tooMany = new ApiError('x', 'MAILBOX_TOO_MANY_MAILBOXES', undefined, 400, undefined, {
      error: 'too_many_mailboxes',
      max: 10,
    })
    expect(mailErrorCode(tooMany)).toBe('too_many_mailboxes')
    expect(
      mailErrorCode(new ApiError('x', 'VALIDATION_ERROR', undefined, 400, undefined, { error: 'tls' })),
    ).toBe('tls')
    expect(isAlreadyAdded(tooMany)).toBe(false)
    const duplicate = new ApiError('x', 'MAILBOX_INVALID_ADDRESS', undefined, 400, undefined, {
      error: 'invalid_address',
      reason: 'already_added',
    })
    expect(isAlreadyAdded(duplicate)).toBe(true)
    expect(isAlreadyAdded(new Error('already_added'))).toBe(false)
  })
})
