import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  cancelSend,
  getDraft,
  knownPeople,
  listMailboxes,
  saveDraft,
  sendDraft,
  type Draft,
  type Mailbox,
} from '@/lib/mail'
import { MailComposer } from './MailComposer'
import { parsePerson, replySubject, forwardSubject } from './compose'

vi.mock('@/lib/mail', async (importOriginal) => {
  const real = await importOriginal<typeof import('@/lib/mail')>()
  return {
    MAIL_ERROR_CODES: real.MAIL_ERROR_CODES,
    ATTACHMENTS_MAX: real.ATTACHMENTS_MAX,
    MAILS_CHANGED_EVENT: real.MAILS_CHANGED_EVENT,
    mailErrorCode: real.mailErrorCode,
    getDraft: vi.fn(),
    listMailboxes: vi.fn(),
    saveDraft: vi.fn(),
    sendDraft: vi.fn(),
    cancelSend: vi.fn(),
    deleteDraft: vi.fn(),
    addDraftFile: vi.fn(),
    removeDraftFile: vi.fn(),
    knownPeople: vi.fn().mockResolvedValue([]),
  }
})
vi.mock('sonner', () => ({ toast: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn() }) }))

const BOX: Mailbox = {
  id: 'mb1',
  address: 'me@gmail.com',
  username: 'me@gmail.com',
  host: 'imap.gmail.com',
  port: 993,
  status: 'ok',
  message_count: 3,
  last_synced_at: null,
  last_error: null,
  created_at: '2026-10-01T12:00:00Z',
  smtp: { host: 'smtp.gmail.com', port: 465, security: 'tls', own_password: false },
}

const DRAFT: Draft = {
  id: 'd1',
  mailbox_id: 'mb1',
  kind: 'reply',
  source_mail_id: 'm1',
  to: [{ name: 'Marie Dupont', address: 'marie@notaire.fr' }],
  cc: [],
  bcc: [],
  subject: 'Re: Compromis',
  body: '\n\nMarie wrote:\n> ok',
  files: [],
  forward: [],
  status: 'draft',
  send_after: null,
  last_error: null,
  updated_at: '2026-10-02T10:00:00Z',
}

describe('MailComposer', () => {
  beforeEach(() => {
    vi.mocked(getDraft).mockReset().mockResolvedValue(DRAFT)
    vi.mocked(listMailboxes).mockReset().mockResolvedValue([BOX])
    vi.mocked(saveDraft).mockReset().mockImplementation(async (_id, e) => ({ ...DRAFT, ...e, forward: [] }))
    vi.mocked(sendDraft).mockReset()
    vi.mocked(cancelSend).mockReset()
  })

  it('adds a typed address, saves as it is written, and sends after ten seconds unless undone', async () => {
    vi.mocked(sendDraft).mockResolvedValue({
      ...DRAFT,
      status: 'queued',
      send_after: new Date(Date.now() + 10_000).toISOString(),
    })
    vi.mocked(cancelSend).mockResolvedValue(DRAFT)
    render(<MailComposer draftId="d1" onClose={vi.fn()} />)

    expect(await screen.findByText('Marie Dupont')).toBeInTheDocument()
    const to = screen.getByRole('combobox', { name: 'To' })
    fireEvent.change(to, { target: { value: 'Paul <paul@example.org>' } })
    fireEvent.keyDown(to, { key: 'Enter' })
    expect(screen.getByText('Paul')).toBeInTheDocument()
    await waitFor(() => expect(saveDraft).toHaveBeenCalled(), { timeout: 2000 })
    expect(vi.mocked(saveDraft).mock.calls.at(-1)?.[1].to).toEqual([
      { name: 'Marie Dupont', address: 'marie@notaire.fr' },
      { name: 'Paul', address: 'paul@example.org' },
    ])

    fireEvent.click(screen.getByRole('button', { name: 'Send' }))
    expect(await screen.findByText(/Sending in \d+ s/)).toBeInTheDocument()
    expect(screen.getByRole('combobox', { name: 'To' })).toBeDisabled()
    fireEvent.click(screen.getByRole('button', { name: 'Undo' }))
    await waitFor(() => expect(cancelSend).toHaveBeenCalledWith('d1'))
    expect(await screen.findByRole('button', { name: 'Send' })).toBeEnabled()
  })

  it('refuses a mailbox without a sending server, and suggests people', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([{ ...BOX, smtp: null }])
    vi.mocked(knownPeople).mockResolvedValue([{ name: 'Bob Martin', address: 'bob@example.org' }])
    render(<MailComposer draftId="d1" onClose={vi.fn()} />)

    expect(await screen.findByText(/Sending is not set for me@gmail.com/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Send' })).toBeDisabled()
    fireEvent.change(screen.getByRole('combobox', { name: 'To' }), { target: { value: 'bob' } })
    fireEvent.mouseDown(await screen.findByText('Bob Martin', {}, { timeout: 2000 }))
    expect(screen.getByText('Bob Martin')).toBeInTheDocument()
  })

  it('warns that a mail whose sending lost its answer may have left', async () => {
    vi.mocked(getDraft).mockResolvedValue({ ...DRAFT, status: 'unknown', last_error: 'outcome_unknown' })
    render(<MailComposer draftId="d1" onClose={vi.fn()} />)
    expect(await screen.findByText(/this mail may have left/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Send anyway' })).toBeInTheDocument()
  })
})

describe('compose helpers', () => {
  it('prefixes a subject once, and reads typed addresses', () => {
    expect(replySubject('Compromis')).toBe('Re: Compromis')
    expect(replySubject('RE: Compromis')).toBe('RE: Compromis')
    expect(forwardSubject('TR: Acte')).toBe('TR: Acte')
    expect(parsePerson('"Marie D." <marie@notaire.fr>')).toEqual({ name: 'Marie D.', address: 'marie@notaire.fr' })
    expect(parsePerson('paul@example.org,')).toEqual({ name: null, address: 'paul@example.org' })
    expect(parsePerson('pas une adresse')).toBeNull()
    expect(parsePerson('a@b')).toBeNull()
  })
})
