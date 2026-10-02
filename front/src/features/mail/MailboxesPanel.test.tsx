import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import { ApiError } from '@/lib/api'
import {
  createMailbox,
  deleteMailbox,
  guessMailbox,
  listMailboxes,
  syncMailbox,
  testMailbox,
  type Mailbox,
} from '@/lib/mail'
import { MailboxesPanel } from './MailboxesPanel'

vi.mock('@/lib/mail', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/mail')>()
  return {
    MAIL_ERROR_CODES: actual.MAIL_ERROR_CODES,
    mailErrorCode: actual.mailErrorCode,
    isAlreadyAdded: actual.isAlreadyAdded,
    listMailboxes: vi.fn(),
    guessMailbox: vi.fn(),
    testMailbox: vi.fn(),
    createMailbox: vi.fn(),
    deleteMailbox: vi.fn(),
    syncMailbox: vi.fn(),
  }
})

const toastError = vi.fn()
const toastSuccess = vi.fn()
vi.mock('sonner', () => ({
  toast: { error: (m: string) => toastError(m), success: (m: string) => toastSuccess(m) },
}))

const SECRET = 'abcd efgh ijkl mnop'

const GMAIL: Mailbox = {
  id: 'mb1',
  address: 'me@gmail.com',
  username: 'me@gmail.com',
  host: 'imap.gmail.com',
  port: 993,
  status: 'ok',
  message_count: 1234,
  last_synced_at: '2026-10-01T12:05:00Z',
  last_error: null,
  smtp: null,
  created_at: '2026-10-01T12:00:00Z',
}

async function openAddForm(address: string) {
  fireEvent.click(await screen.findByRole('button', { name: 'Add a mailbox' }))
  fireEvent.change(screen.getByLabelText('Email address'), { target: { value: ` ${address} ` } })
  fireEvent.click(screen.getByRole('button', { name: 'Next' }))
  return screen.findByLabelText('App password')
}

describe('MailboxesPanel', () => {
  beforeEach(() => {
    for (const fn of [listMailboxes, guessMailbox, testMailbox, createMailbox, deleteMailbox, syncMailbox]) {
      vi.mocked(fn).mockReset()
    }
    toastError.mockReset()
    toastSuccess.mockReset()
  })

  it('reminds that copies are read-only and private', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([])
    render(<MailboxesPanel />)
    expect(await screen.findByText('No mailbox connected.')).toBeInTheDocument()
    expect(screen.getByText(/nothing is sent, deleted, moved or marked as read/i)).toBeInTheDocument()
    expect(screen.getByText(/nobody else in the household/i)).toBeInTheDocument()
  })

  it('adds a mailbox: guesses the server, tests, adds, and forgets the password', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([])
    vi.mocked(guessMailbox).mockResolvedValue({ host: 'imap.gmail.com', port: 993, provider: 'gmail' })
    vi.mocked(testMailbox).mockResolvedValue({ ok: true, error: null })
    vi.mocked(createMailbox).mockResolvedValue({ ...GMAIL, status: 'pending', message_count: 0, last_synced_at: null })
    render(<MailboxesPanel />)

    const password = await openAddForm('me@gmail.com')
    expect(guessMailbox).toHaveBeenCalledWith('me@gmail.com')
    expect(screen.getByText('Server recognised: Gmail.')).toBeInTheDocument()
    // The guess is only a starting point: each field stays editable.
    expect(screen.getByLabelText('IMAP server')).toHaveValue('imap.gmail.com')
    expect(screen.getByLabelText('Port')).toHaveValue('993')
    expect(screen.getByLabelText('Username')).toHaveValue('me@gmail.com')
    expect(screen.getByText(/2-Step Verification/)).toBeInTheDocument()

    expect(password).toHaveAttribute('type', 'password')
    expect(password).toHaveAttribute('autocomplete', 'new-password')
    expect(screen.getByRole('button', { name: 'Test' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Add' })).toBeDisabled()

    fireEvent.change(password, { target: { value: SECRET } })
    // Never written into the page's markup.
    expect(password.getAttribute('value') ?? '').toBe('')

    fireEvent.click(screen.getByRole('button', { name: 'Test' }))
    const sent = { address: 'me@gmail.com', username: 'me@gmail.com', password: SECRET, host: 'imap.gmail.com', port: 993 }
    await waitFor(() => expect(testMailbox).toHaveBeenCalledWith(sent))
    expect(await screen.findByRole('status')).toHaveTextContent('Connection works')
    // Kept between Test and Add: typed once.
    expect(password).toHaveValue(SECRET)

    fireEvent.click(screen.getByRole('button', { name: 'Add' }))
    await waitFor(() => expect(createMailbox).toHaveBeenCalledWith(sent))
    expect(await screen.findByText('me@gmail.com')).toBeInTheDocument()
    expect(screen.getByText(/Waiting for the first copy/)).toBeInTheDocument()
    expect(password).toHaveValue('')
    expect(screen.queryByLabelText('App password')).toBeNull()
    expect(toastSuccess).toHaveBeenCalledWith('Mailbox added: the first copy starts.')
    expect(document.body.innerHTML).not.toContain('abcd')
  })

  it('lets the server be typed when the address is not recognised', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([])
    vi.mocked(guessMailbox).mockResolvedValue({ host: '', port: 993, provider: null })
    vi.mocked(testMailbox).mockResolvedValue({ ok: true, error: null })
    render(<MailboxesPanel />)

    const password = await openAddForm('me@example.org')
    expect(screen.getByText(/Server not recognised: type it in/)).toBeInTheDocument()
    fireEvent.change(password, { target: { value: SECRET } })
    expect(screen.getByRole('button', { name: 'Test' })).toBeDisabled()
    fireEvent.change(screen.getByLabelText('IMAP server'), { target: { value: ' mail.example.org ' } })
    fireEvent.change(screen.getByLabelText('Port'), { target: { value: '143' } })
    fireEvent.change(screen.getByLabelText('Username'), { target: { value: 'me' } })
    fireEvent.click(screen.getByRole('button', { name: 'Test' }))
    await waitFor(() =>
      expect(testMailbox).toHaveBeenCalledWith({
        address: 'me@example.org',
        username: 'me',
        password: SECRET,
        host: 'mail.example.org',
        port: 143,
      }),
    )
  })

  it('says why a test failed', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([])
    vi.mocked(guessMailbox).mockResolvedValue({ host: 'imap.mail.me.com', port: 993, provider: 'icloud' })
    vi.mocked(testMailbox).mockResolvedValue({ ok: false, error: 'auth_failed' })
    render(<MailboxesPanel />)

    const password = await openAddForm('me@icloud.com')
    expect(screen.getByText(/account\.apple\.com/)).toBeInTheDocument()
    fireEvent.change(password, { target: { value: SECRET } })
    fireEvent.click(screen.getByRole('button', { name: 'Test' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not connect: Password refused')
    expect(document.body.textContent).not.toContain('abcd')
  })

  it('a refused add says why and clears the password', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([])
    vi.mocked(guessMailbox).mockResolvedValue({ host: 'imap.gmail.com', port: 993, provider: 'gmail' })
    vi.mocked(createMailbox).mockRejectedValue(
      new ApiError('Could not sign in', 'MAILBOX_UNREACHABLE', undefined, 400, undefined, { error: 'unreachable' }),
    )
    render(<MailboxesPanel />)

    const password = await openAddForm('me@gmail.com')
    fireEvent.change(password, { target: { value: SECRET } })
    fireEvent.click(screen.getByRole('button', { name: 'Add' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not add this mailbox: Server unreachable')
    expect(password).toHaveValue('')
    expect(screen.getByRole('button', { name: 'Add' })).toBeDisabled()
    expect(screen.getByText('No mailbox connected.')).toBeInTheDocument()
  })

  it('says when the address is already connected, not that it is invalid', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([])
    vi.mocked(guessMailbox).mockResolvedValue({ host: 'imap.gmail.com', port: 993, provider: 'gmail' })
    vi.mocked(createMailbox).mockRejectedValue(
      new ApiError('Already added', 'MAILBOX_INVALID_ADDRESS', undefined, 400, undefined, {
        error: 'invalid_address',
        reason: 'already_added',
      }),
    )
    render(<MailboxesPanel />)

    const password = await openAddForm('me@gmail.com')
    fireEvent.change(password, { target: { value: SECRET } })
    fireEvent.click(screen.getByRole('button', { name: 'Add' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('This mailbox is already connected.')
    expect(screen.getByRole('alert')).not.toHaveTextContent('Invalid')
  })

  it('shows each mailbox with its count, last copy and readable error, in the language on screen', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([
      GMAIL,
      { ...GMAIL, id: 'mb2', address: 'me@fastmail.com', host: 'imap.fastmail.com', status: 'error', last_error: 'unreachable' },
    ])
    render(<MailboxesPanel />)
    expect(await screen.findAllByText(/1,234 mails · last copied/)).toHaveLength(2)
    expect(screen.getByRole('alert')).toHaveTextContent('Last copy failed: Server unreachable')

    await i18n.changeLanguage('fr')
    expect(await screen.findByRole('alert')).toHaveTextContent('Dernière copie échouée : Serveur injoignable')
    expect(screen.getAllByText(/1\s234 mails · dernière copie/)).toHaveLength(2)
  })

  it('removes a mailbox only once confirmed', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([GMAIL])
    vi.mocked(deleteMailbox).mockResolvedValue(undefined)
    render(<MailboxesPanel />)

    fireEvent.click(await screen.findByRole('button', { name: 'Remove me@gmail.com' }))
    let dialog = await screen.findByRole('alertdialog')
    expect(dialog).toHaveTextContent('The mails copied into Devotion are erased; your real mailbox is not touched.')
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }))
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(deleteMailbox).not.toHaveBeenCalled()

    fireEvent.click(screen.getByRole('button', { name: 'Remove me@gmail.com' }))
    dialog = await screen.findByRole('alertdialog')
    fireEvent.click(within(dialog).getByRole('button', { name: 'Remove' }))
    await waitFor(() => expect(deleteMailbox).toHaveBeenCalledWith('mb1'))
    expect(await screen.findByText('No mailbox connected.')).toBeInTheDocument()
    expect(toastSuccess).toHaveBeenCalledWith('Mailbox removed')
  })

  it('copies now on demand', async () => {
    vi.mocked(listMailboxes).mockResolvedValue([GMAIL])
    vi.mocked(syncMailbox).mockResolvedValue({ ...GMAIL, status: 'syncing' })
    render(<MailboxesPanel />)

    fireEvent.click(await screen.findByRole('button', { name: 'Synchronise me@gmail.com' }))
    await waitFor(() => expect(syncMailbox).toHaveBeenCalledWith('mb1'))
    expect(await screen.findByText(/Copying…/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Synchronise me@gmail.com' })).toBeDisabled()
  })
})
