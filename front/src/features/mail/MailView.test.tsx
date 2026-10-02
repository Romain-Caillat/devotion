import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  createDraft,
  getAttachment,
  getMail,
  listMailboxes,
  listMails,
  setMailSeen,
  setSenderImages,
  type Mail,
  type Mailbox,
  type MailSummary,
} from '@/lib/mail'
import { MailView } from './MailView'

vi.mock('@/lib/mail', async (importOriginal) => {
  const real = await importOriginal<typeof import('@/lib/mail')>()
  return {
    MAIL_ERROR_CODES: real.MAIL_ERROR_CODES,
    REMOTE_IMAGE_PREFIX: real.REMOTE_IMAGE_PREFIX,
    mailErrorCode: real.mailErrorCode,
    listMailboxes: vi.fn(),
    listMails: vi.fn(),
    getMail: vi.fn(),
    getInlineImages: vi.fn().mockResolvedValue([]),
    getRemoteImage: vi.fn(),
    getAttachment: vi.fn(),
    setSenderImages: vi.fn(),
    setMailSeen: vi.fn().mockResolvedValue({ seen: true }),
    createDraft: vi.fn(),
  }
})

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
  smtp: { host: 'smtp.gmail.com', port: 465, security: 'tls', own_password: false },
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
    seen: true,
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
  html: null,
  html_truncated: false,
  remote_images: 0,
  inline_images: 0,
  images_allowed: false,
  attachments: [
    { index: 0, name: 'facture.pdf', size: 123456, mime: 'application/pdf', previewable: true, readable: true },
    { index: 2, name: null, size: null, mime: null, previewable: false, readable: true },
    { index: 3, name: 'ancien.pdf', size: 10, mime: 'application/pdf', previewable: true, readable: false },
  ],
}

/** A newsletter with its layout: a remote image and an embedded logo. */
const LAYOUT: Mail = {
  ...FULL,
  subject: 'La Gazette',
  text: 'Cette semaine',
  text_truncated: false,
  html: '<style>.col{width:600px}</style><table class="col"><tr><td><h1>Cette semaine</h1><img src="cid:devotion-remote-0" alt="banniere"><img src="cid:logo@corp"></td></tr></table>',
  remote_images: 1,
  inline_images: 1,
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
    vi.mocked(getAttachment).mockReset()
    vi.mocked(setSenderImages).mockReset()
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

  it('shows unread mails apart, marks one read when opened, and unread on request', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([BOX])
    vi.mocked(listMails).mockResolvedValue({
      items: [summary('m1', { seen: false }), summary('m2')],
      next_before: null,
    })
    vi.mocked(getMail).mockResolvedValue({ ...FULL, seen: false })
    vi.mocked(setMailSeen).mockClear()
    renderView()

    const list = await screen.findByRole('list', { name: 'Mail list' })
    expect(within(list).getAllByText('Unread')).toHaveLength(1)
    fireEvent.click(within(list).getAllByRole('button')[0])
    await waitFor(() => expect(setMailSeen).toHaveBeenCalledWith('m1', true))
    await waitFor(() => expect(within(list).queryByText('Unread')).toBeNull())

    fireEvent.click(await screen.findByRole('button', { name: 'Mark as unread' }))
    await waitFor(() => expect(setMailSeen).toHaveBeenLastCalledWith('m1', false))
    expect(await within(list).findByText('Unread')).toBeInTheDocument()
  })

  it('a reply starts a draft with its subject and the quoted text, then opens it', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([BOX])
    vi.mocked(listMails).mockResolvedValue({ items: [summary('m1')], next_before: null })
    vi.mocked(getMail).mockResolvedValue({ ...FULL, subject: 'Compromis', text: 'Le compromis est prêt.\nÀ lundi.' })
    vi.mocked(createDraft).mockResolvedValue({ id: 'd1' } as Awaited<ReturnType<typeof createDraft>>)
    renderView('/mails/m1')

    fireEvent.click(await screen.findByRole('button', { name: 'Reply' }))
    await waitFor(() => expect(createDraft).toHaveBeenCalled())
    const input = vi.mocked(createDraft).mock.calls[0][0]
    expect(input).toMatchObject({ kind: 'reply', source_mail_id: 'm1', subject: 'Re: Compromis' })
    expect(input.body).toMatch(/^\n\nOn .*, Alice Martin <alice@example.com> wrote:\n> Le compromis est prêt.\n> À lundi.$/)
    await waitFor(() => expect(screen.getByTestId('where')).toHaveTextContent('/mails/draft/d1'))
  })

  it('searches the mails by words, after a pause in typing', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([BOX])
    vi.mocked(listMails).mockImplementation(async ({ q }) =>
      q ? { items: [], next_before: null } : { items: [summary('m1')], next_before: null },
    )
    renderView()

    const field = await screen.findByLabelText('Search mail')
    fireEvent.change(field, { target: { value: '  facture edf ' } })
    await waitFor(() =>
      expect(listMails).toHaveBeenLastCalledWith({ mailboxId: 'mb1', folder: 'inbox', q: 'facture edf' }),
    )
    expect(await screen.findByText('No mail matches “facture edf”.')).toBeInTheDocument()
    fireEvent.change(field, { target: { value: '' } })
    expect(await screen.findByRole('button', { name: /Subject m1/ })).toBeInTheDocument()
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

  it('opens a mail without layout as plain text: headers, text, cut-short note, attachments', async () => {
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
    // A PDF opens or saves; an unknown type only saves.
    expect(within(article).getByRole('button', { name: 'Open facture.pdf' })).toBeInTheDocument()
    expect(within(article).queryByRole('button', { name: 'Open Unnamed attachment' })).toBeNull()
    expect(within(article).queryByRole('tab', { name: 'Layout' })).toBeNull()
    // Copied before parts were located: no button that would fail.
    expect(within(article).queryByRole('button', { name: 'Download ancien.pdf' })).toBeNull()
    expect(within(article).getByText('Available after the next copy')).toBeInTheDocument()

    // Nothing in the mail became markup: no image, script, frame or link.
    expect(container.querySelector('img, script, iframe, a')).toBeNull()
    expect(within(article).queryByRole('link')).toBeNull()
  })

  it('opens a mail with its layout in a frame that runs nothing, and plain text on request', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([BOX])
    vi.mocked(listMails).mockResolvedValue({ items: [summary('m1')], next_before: null })
    vi.mocked(getMail).mockResolvedValue(LAYOUT)
    renderView('/mails/m1')

    const frame = (await screen.findByTitle('Mail content')) as HTMLIFrameElement
    const sandbox = frame.getAttribute('sandbox') ?? ''
    expect(sandbox.split(' ')).not.toContain('allow-scripts')
    const doc = frame.getAttribute('srcdoc') ?? ''
    expect(doc).toContain('Content-Security-Policy')
    expect(doc).toContain("default-src 'none'")
    expect(doc).toContain('<h1>Cette semaine</h1>')
    // No image has an address before this screen places it.
    expect(doc).not.toMatch(/<img[^>]*\ssrc=/)
    expect(doc).toContain('data-cid="devotion-remote-0"')
    expect(doc).toContain('data-cid="logo@corp"')

    fireEvent.click(screen.getByRole('tab', { name: 'Plain text' }))
    expect(await screen.findByText('Cette semaine')).toBeInTheDocument()
    expect(screen.queryByTitle('Mail content')).toBeNull()
  })

  it('asks before showing remote images, and remembers a trusted sender', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([BOX])
    vi.mocked(listMails).mockResolvedValue({ items: [summary('m1')], next_before: null })
    vi.mocked(getMail).mockResolvedValue(LAYOUT)
    vi.mocked(setSenderImages).mockResolvedValue({ allowed: true })
    renderView('/mails/m1')

    expect(await screen.findByText(/Remote images hidden/)).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Always for this sender' }))
    await waitFor(() => expect(setSenderImages).toHaveBeenCalledWith('m1', true))
    expect(await screen.findByText(/Images always shown for this sender/)).toBeInTheDocument()
    expect(screen.queryByText(/Remote images hidden/)).toBeNull()
  })

  it('a trusted sender shows its images without the banner', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([BOX])
    vi.mocked(listMails).mockResolvedValue({ items: [summary('m1')], next_before: null })
    vi.mocked(getMail).mockResolvedValue({ ...LAYOUT, images_allowed: true })
    renderView('/mails/m1')

    expect(await screen.findByTitle('Mail content')).toBeInTheDocument()
    expect(screen.queryByText(/Remote images hidden/)).toBeNull()
    expect(screen.getByRole('button', { name: 'Stop showing them automatically' })).toBeInTheDocument()
  })

  it('saves an attachment read from the mailbox on click', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([BOX])
    vi.mocked(listMails).mockResolvedValue({ items: [summary('m1')], next_before: null })
    vi.mocked(getMail).mockResolvedValue(FULL)
    vi.mocked(getAttachment).mockResolvedValue(new Blob(['x']))
    const createObjectURL = vi.fn(() => 'blob:mail')
    Object.assign(URL, { createObjectURL, revokeObjectURL: vi.fn() })
    renderView('/mails/m1')

    fireEvent.click(await screen.findByRole('button', { name: 'Download Unnamed attachment' }))
    await waitFor(() => expect(getAttachment).toHaveBeenCalledWith('m1', 2))
    await waitFor(() => expect(createObjectURL).toHaveBeenCalled())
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
