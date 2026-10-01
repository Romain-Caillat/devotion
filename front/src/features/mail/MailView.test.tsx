import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { getMail, listMailboxes, listMails, type Mail, type Mailbox, type MailSummary } from '@/lib/mail'
import { MailView } from './MailView'

vi.mock('@/lib/mail', async (importOriginal) => ({
  MAIL_ERROR_CODES: (await importOriginal<typeof import('@/lib/mail')>()).MAIL_ERROR_CODES,
  listMailboxes: vi.fn(),
  listMails: vi.fn(),
  getMail: vi.fn(),
}))

vi.mock('sonner', () => ({ toast: { error: vi.fn(), success: vi.fn() } }))

const viewport = vi.hoisted(() => ({ mobile: false }))
vi.mock('@/hooks/use-is-mobile', () => ({ useIsMobile: () => viewport.mobile }))

const BOX: Mailbox = {
  id: 'mb1',
  address: 'me@gmail.com',
  username: 'me@gmail.com',
  host: 'imap.gmail.com',
  port: 993,
  status: 'ok',
  message_count: 3,
  last_synced_at: '2026-10-01T12:05:00Z',
  last_error: null,
  created_at: '2026-10-01T12:00:00Z',
}

function summary(id: string, over: Partial<MailSummary> = {}): MailSummary {
  return {
    id,
    mailbox_id: 'mb1',
    folder: 'inbox',
    from_name: 'Alice Martin',
    from_address: 'alice@example.com',
    to: [{ name: null, address: 'me@gmail.com' }],
    subject: `Subject ${id}`,
    date: '2026-09-30T09:00:00Z',
    snippet: `Snippet ${id}`,
    has_attachments: false,
    ...over,
  }
}

const HOSTILE = '<img src=x onerror=alert(1)>'
const HOSTILE_TEXT = 'Hello <script>alert("x")</script> <a href="https://track.example/p">click</a>\nSecond line'

const FULL: Mail = {
  ...summary('m1', { subject: HOSTILE, has_attachments: true }),
  cc: [{ name: 'Bob', address: 'bob@example.com' }],
  text: HOSTILE_TEXT,
  text_truncated: true,
  attachments: [
    { name: 'facture.pdf', size: 123456, mime: 'application/pdf' },
    { name: null, size: null, mime: null },
  ],
}

function Where() {
  const { pathname, hash } = useLocation()
  return <p data-testid="where">{pathname + hash}</p>
}

function renderView(entry = '/mails') {
  return render(
    <MemoryRouter initialEntries={[entry]}>
      <Routes>
        <Route path="/mails/:id?" element={<MailView />} />
        <Route path="/settings" element={<p>settings</p>} />
      </Routes>
      <Where />
    </MemoryRouter>,
  )
}

describe('MailView', () => {
  beforeEach(() => {
    vi.mocked(listMailboxes).mockReset()
    vi.mocked(listMails).mockReset()
    vi.mocked(getMail).mockReset()
    viewport.mobile = false
  })

  it('with no mailbox, leads to Settings › Mail', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([])
    renderView()
    expect(await screen.findByRole('heading', { name: 'No mailbox connected' })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Add a mailbox' }))
    expect(screen.getByTestId('where')).toHaveTextContent('/settings#mails')
    expect(listMails).not.toHaveBeenCalled()
  })

  it('lists the newest mails first, by folder, and loads older ones', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([BOX])
    vi.mocked(listMails).mockImplementation(async ({ folder, before }) => {
      if (folder === 'sent') {
        return {
          items: [summary('s1', { folder: 'sent', to: [{ name: 'Carol', address: 'carol@example.com' }] })],
          next_before: null,
        }
      }
      return before
        ? { items: [summary('m2'), summary('m3')], next_before: null }
        : { items: [summary('m1'), summary('m2')], next_before: '2026-09-29T00:00:00Z' }
    })
    renderView()

    const list = await screen.findByRole('list', { name: 'Mail list' })
    expect(within(list).getAllByRole('button').map((b) => b.textContent)).toEqual([
      expect.stringContaining('Subject m1'),
      expect.stringContaining('Subject m2'),
    ])
    // One mailbox: asked by its id; no filter to choose.
    expect(listMails).toHaveBeenCalledWith({ mailboxId: 'mb1', folder: 'inbox' })
    expect(screen.queryByLabelText('Mailbox')).toBeNull()

    fireEvent.click(screen.getByRole('button', { name: 'Load older mail' }))
    await waitFor(() =>
      expect(listMails).toHaveBeenCalledWith({ mailboxId: 'mb1', folder: 'inbox', before: '2026-09-29T00:00:00Z' }),
    )
    await waitFor(() => expect(within(list).getAllByRole('button')).toHaveLength(3))
    expect(screen.queryByRole('button', { name: 'Load older mail' })).toBeNull()

    fireEvent.click(screen.getByRole('tab', { name: 'Sent' }))
    expect(await screen.findByText('To: Carol')).toBeInTheDocument()
    expect(listMails).toHaveBeenLastCalledWith({ mailboxId: 'mb1', folder: 'sent' })
  })

  it('filters by mailbox when there are several', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([BOX, { ...BOX, id: 'mb2', address: 'me@icloud.com' }])
    vi.mocked(listMails).mockResolvedValue({ items: [summary('m1')], next_before: null })
    renderView()

    const filter = await screen.findByLabelText('Mailbox')
    await waitFor(() => expect(listMails).toHaveBeenCalledWith({ mailboxId: undefined, folder: 'inbox' }))
    fireEvent.change(filter, { target: { value: 'mb2' } })
    await waitFor(() => expect(listMails).toHaveBeenLastCalledWith({ mailboxId: 'mb2', folder: 'inbox' }))
  })

  it('opens a mail as plain text: headers, text, cut-short note, attachments by name and size', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([BOX])
    vi.mocked(listMails).mockResolvedValue({
      items: [summary('m1', { subject: HOSTILE, has_attachments: true })],
      next_before: null,
    })
    vi.mocked(getMail).mockResolvedValue(FULL)
    const { container } = renderView()

    // The subject in the list is text too.
    const row = await screen.findByRole('button', { name: new RegExp(HOSTILE.replace(/[()]/g, '\\$&')) })
    fireEvent.click(row)
    expect(screen.getByTestId('where')).toHaveTextContent('/mails/m1')
    await waitFor(() => expect(getMail).toHaveBeenCalledWith('m1'))

    const article = await screen.findByRole('article')
    expect(within(article).getByRole('heading', { level: 2 })).toHaveTextContent(HOSTILE)
    expect(article).toHaveTextContent('Alice Martin <alice@example.com>')
    expect(article).toHaveTextContent('me@gmail.com')
    expect(article).toHaveTextContent('Bob <bob@example.com>')
    expect(article).toHaveTextContent('<script>alert("x")</script>')
    expect(article).toHaveTextContent('Text cut short')
    expect(within(article).getByText('facture.pdf')).toBeInTheDocument()
    expect(within(article).getByText('123.5 kB')).toBeInTheDocument()
    expect(within(article).getByText('Unnamed attachment')).toBeInTheDocument()

    // Nothing in the mail became markup: no image, script or link, and
    // the attachments cannot be downloaded.
    expect(container.querySelector('img, script, iframe, a')).toBeNull()
    expect(within(article).queryByRole('link')).toBeNull()
  })

  it('on a phone, shows the list, then the mail with a way back', async () => {
    viewport.mobile = true
    vi.mocked(listMailboxes).mockResolvedValue([BOX])
    vi.mocked(listMails).mockResolvedValue({ items: [summary('m1')], next_before: null })
    vi.mocked(getMail).mockResolvedValue({ ...FULL, subject: 'Hello' })
    renderView()

    fireEvent.click(await screen.findByRole('button', { name: /Subject m1/ }))
    expect(await screen.findByRole('heading', { name: 'Hello' })).toBeInTheDocument()
    expect(screen.queryByRole('list', { name: 'Mail list' })).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Back to the list' }))
    expect(await screen.findByRole('list', { name: 'Mail list' })).toBeInTheDocument()
    expect(screen.getByTestId('where')).toHaveTextContent('/mails')
  })

  it('on a phone, a mail opened from a link goes back to the list too', async () => {
    viewport.mobile = true
    vi.mocked(listMailboxes).mockResolvedValue([BOX])
    vi.mocked(listMails).mockResolvedValue({ items: [summary('m1')], next_before: null })
    vi.mocked(getMail).mockResolvedValue({ ...FULL, subject: 'Hello' })
    renderView('/mails/m1')

    expect(await screen.findByRole('heading', { name: 'Hello' })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Back to the list' }))
    expect(await screen.findByRole('list', { name: 'Mail list' })).toBeInTheDocument()
    expect(screen.getByTestId('where')).toHaveTextContent('/mails')
  })
})
