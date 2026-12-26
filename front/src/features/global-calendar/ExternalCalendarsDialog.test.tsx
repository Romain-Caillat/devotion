import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  ApiError,
  createExternalCalendar,
  deleteExternalCalendar,
  listExternalCalendars,
  refreshExternalCalendar,
  type ExternalCalendar,
} from '@/lib/api'
import { ExternalCalendarsDialog } from './ExternalCalendarsDialog'

vi.mock('@/lib/api', async (importOriginal) => ({
  ApiError: (await importOriginal<typeof import('@/lib/api')>()).ApiError,
  listExternalCalendars: vi.fn(),
  createExternalCalendar: vi.fn(),
  refreshExternalCalendar: vi.fn(),
  deleteExternalCalendar: vi.fn(),
}))

const toastError = vi.fn()
vi.mock('sonner', () => ({ toast: { error: (m: string) => toastError(m), success: vi.fn() } }))

const WORK: ExternalCalendar = {
  id: 'c1',
  name: 'Work',
  host: 'calendar.google.com',
  createdAt: '2026-09-01T10:00:00Z',
  lastSyncedAt: '2026-09-26T08:00:00Z',
  lastAttemptAt: '2026-09-26T08:00:00Z',
  lastError: null,
  eventCount: 12,
}

function renderDialog(onChanged = vi.fn()) {
  render(<ExternalCalendarsDialog open onOpenChange={() => {}} onChanged={onChanged} />)
  return onChanged
}

describe('ExternalCalendarsDialog', () => {
  beforeEach(() => {
    vi.mocked(listExternalCalendars).mockReset()
    vi.mocked(createExternalCalendar).mockReset()
    vi.mocked(refreshExternalCalendar).mockReset()
    vi.mocked(deleteExternalCalendar).mockReset()
    toastError.mockReset()
  })

  it('adds a calendar by its address and lists it by host only', async () => {
    vi.mocked(listExternalCalendars).mockResolvedValue([])
    vi.mocked(createExternalCalendar).mockResolvedValue(WORK)
    const onChanged = renderDialog()
    expect(await screen.findByText('No external calendar yet.')).toBeInTheDocument()

    const secret = 'webcal://calendar.google.com/calendar/ical/private-abc/basic.ics'
    fireEvent.change(screen.getByLabelText('Calendar name'), { target: { value: ' Work ' } })
    fireEvent.change(screen.getByLabelText('Calendar address'), { target: { value: ` ${secret} ` } })
    fireEvent.click(screen.getByRole('button', { name: 'Add calendar' }))

    await waitFor(() => expect(createExternalCalendar).toHaveBeenCalledWith('Work', secret))
    expect(await screen.findByText(/calendar\.google\.com · 12 events/)).toBeInTheDocument()
    // The address is cleared, and never displayed.
    expect(screen.getByLabelText('Calendar address')).toHaveValue('')
    expect(screen.queryByText(/private-abc/)).toBeNull()
    expect(onChanged).toHaveBeenCalled()
  })

  it('tells why an address was refused', async () => {
    vi.mocked(listExternalCalendars).mockResolvedValue([])
    // A validation refusal with no translated text: the server's
    // English sentence stays in the logs, the toast says it failed.
    vi.mocked(createExternalCalendar).mockRejectedValue(
      new ApiError(
        'Could not read this calendar: The address did not return a calendar',
        'VALIDATION_ERROR',
        undefined,
        400,
      ),
    )
    renderDialog()
    await screen.findByText('No external calendar yet.')
    fireEvent.change(screen.getByLabelText('Calendar name'), { target: { value: 'Oops' } })
    fireEvent.change(screen.getByLabelText('Calendar address'), { target: { value: 'https://example.com' } })
    fireEvent.click(screen.getByRole('button', { name: 'Add calendar' }))
    await waitFor(() => expect(toastError).toHaveBeenCalledWith('Could not add this calendar'))
    expect(screen.getByText('No external calendar yet.')).toBeInTheDocument()
  })

  it('shows a failed update, refreshes and removes', async () => {
    vi.mocked(listExternalCalendars).mockResolvedValue([
      {
        ...WORK,
        lastError: 'server wording',
        lastErrorCode: 'CALENDAR_FETCH_HTTP_STATUS',
        lastErrorParams: { status: 404 },
      },
    ])
    vi.mocked(refreshExternalCalendar).mockResolvedValue({ ...WORK, eventCount: 3 })
    vi.mocked(deleteExternalCalendar).mockResolvedValue(undefined)
    const onChanged = renderDialog()

    expect(await screen.findByRole('alert')).toHaveTextContent('HTTP 404')
    fireEvent.click(screen.getByRole('button', { name: 'Refresh Work' }))
    await waitFor(() => expect(refreshExternalCalendar).toHaveBeenCalledWith('c1'))
    expect(await screen.findByText(/3 events/)).toBeInTheDocument()
    expect(screen.queryByRole('alert')).toBeNull()

    fireEvent.click(screen.getByRole('button', { name: 'Remove Work' }))
    const confirm = await screen.findByRole('alertdialog', { name: 'Remove "Work"?' })
    expect(deleteExternalCalendar).not.toHaveBeenCalled()
    fireEvent.click(within(confirm).getByRole('button', { name: 'Remove' }))
    await waitFor(() => expect(deleteExternalCalendar).toHaveBeenCalledWith('c1'))
    expect(await screen.findByText('No external calendar yet.')).toBeInTheDocument()
    expect(onChanged).toHaveBeenCalledTimes(2)
  })

  it('a healthy calendar keeps Remove visible and refreshes from its row menu', async () => {
    vi.mocked(listExternalCalendars).mockResolvedValue([WORK])
    vi.mocked(refreshExternalCalendar).mockResolvedValue({ ...WORK, eventCount: 5 })
    vi.mocked(deleteExternalCalendar).mockResolvedValue(undefined)
    renderDialog()

    const row = (await screen.findByText('Work')).closest('li') as HTMLElement
    expect(screen.getByRole('button', { name: 'Remove Work' })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Refresh Work' })).toBeNull()

    fireEvent.contextMenu(row)
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Refresh' }))
    await waitFor(() => expect(refreshExternalCalendar).toHaveBeenCalledWith('c1'))
    expect(await screen.findByText(/5 events/)).toBeInTheDocument()

    // Keyboard path: Shift+F10 on the focused row.
    row.focus()
    fireEvent.keyDown(row, { key: 'F10', shiftKey: true })
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Remove' }))
    const confirm = await screen.findByRole('alertdialog')
    fireEvent.click(within(confirm).getByRole('button', { name: 'Remove' }))
    await waitFor(() => expect(deleteExternalCalendar).toHaveBeenCalledWith('c1'))
  })
})
