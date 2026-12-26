import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { MemoryRouter } from 'react-router'
import type { GlobalMatch, GlobalQuerySource } from '@/lib/api'
import type { BlockChangeEvent } from '@/lib/useBlockChangeSubscription'
import { stubViewport } from '@/test-fixtures'

vi.mock('@/lib/api', async (importOriginal) => ({
  ApiError: (await importOriginal<typeof import('@/lib/api')>()).ApiError,
  createEntry: vi.fn(),
  listExternalEvents: vi.fn(),
  listGlobalQuerySources: vi.fn(),
  queryAcrossDatabases: vi.fn(),
  updateEntryValues: vi.fn(),
}))

let pushEvent: (e: BlockChangeEvent) => void = () => {}
vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: (cb: (e: BlockChangeEvent) => void) => {
    pushEvent = cb
  },
}))

const navigateMock = vi.fn()
vi.mock('react-router', async () => {
  const actual = await vi.importActual<typeof import('react-router')>('react-router')
  return { ...actual, useNavigate: () => navigateMock }
})

import {
  createEntry,
  listExternalEvents,
  listGlobalQuerySources,
  queryAcrossDatabases,
  updateEntryValues,
} from '@/lib/api'
import type { ExternalEvent } from '@/lib/api'
import { GlobalCalendarView } from './GlobalCalendarView'

const BILLS: GlobalQuerySource = {
  id: 'db-bills',
  title: 'Bills',
  canWrite: true,
  properties: [{ name: 'Due', type: 'date', tags: ['is-deadline'] }],
}
const TRIPS: GlobalQuerySource = {
  id: 'db-trips',
  title: 'Trips',
  canWrite: true,
  properties: [
    { name: 'Leaves', type: 'date', tags: ['is-event'] },
    { name: 'Returns', type: 'date', tags: ['is-event'] },
  ],
}
const SHARED: GlobalQuerySource = {
  id: 'db-shared',
  title: 'Family',
  canWrite: false,
  properties: [{ name: 'On', type: 'date', tags: ['is-event'] }],
}

function match(entryId: string, title: string, db: string, property: string, date: string, tag: GlobalMatch['tag'] = 'is-event'): GlobalMatch {
  return { entryId, entryTitle: title, databaseId: db, property, tag, valueDate: date }
}

function answer(matches: GlobalMatch[]) {
  const titles: Record<string, string> = { 'db-bills': 'Bills', 'db-trips': 'Trips', 'db-shared': 'Family' }
  const ids = [...new Set(matches.map((m) => m.databaseId))]
  return { matches, databases: ids.map((id) => ({ id, title: titles[id] })), truncated: false }
}

function externalEvent(uid: string, title: string, start: string, end: string, allDay: boolean): ExternalEvent {
  return { calendarId: 'cal-work', uid, title, location: 'Main street', start, end, allDay }
}

function renderView(onEntryCreated = vi.fn()) {
  render(
    <MemoryRouter>
      <GlobalCalendarView onEntryCreated={onEntryCreated} />
    </MemoryRouter>,
  )
  return onEntryCreated
}

function cell(dayKey: string): HTMLElement {
  const el = document.querySelector<HTMLElement>(`[role="gridcell"][data-day-key="${dayKey}"]`)
  if (!el) throw new Error(`no cell ${dayKey}`)
  return el
}

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true })
  vi.setSystemTime(new Date('2026-04-15T12:00:00Z'))
  vi.mocked(listGlobalQuerySources).mockReset().mockResolvedValue([BILLS, TRIPS, SHARED])
  vi.mocked(queryAcrossDatabases).mockReset()
  vi.mocked(listExternalEvents).mockReset().mockResolvedValue({ calendars: [], events: [], truncated: false })
  vi.mocked(createEntry).mockReset()
  vi.mocked(updateEntryValues).mockReset()
  navigateMock.mockReset()
})

afterEach(() => {
  vi.useRealTimers()
})

describe('GlobalCalendarView', () => {
  it('shows the dates of several databases together, each on its day, one colour per database', async () => {
    vi.mocked(queryAcrossDatabases).mockResolvedValue(
      answer([
        match('e-rent', 'Rent', 'db-bills', 'Due', '2026-04-02T00:00:00Z', 'is-deadline'),
        match('e-rome', 'Rome', 'db-trips', 'Leaves', '2026-04-10T00:00:00Z'),
        match('e-rome', 'Rome', 'db-trips', 'Returns', '2026-04-17T00:00:00Z'),
        // Deadline and event on the same column: still one chip.
        match('e-bday', 'Birthday', 'db-shared', 'On', '2026-04-20T00:00:00Z'),
        match('e-bday', 'Birthday', 'db-shared', 'On', '2026-04-20T00:00:00Z', 'is-deadline'),
      ]),
    )
    renderView()
    await screen.findByRole('button', { name: 'Open Rent' })

    // The query covers the whole visible grid: Monday 30 March to 11 May.
    const q = vi.mocked(queryAcrossDatabases).mock.calls.at(-1)![0]
    expect(q.tags).toEqual(['is-deadline', 'is-event'])
    expect(q.conditions).toEqual([
      { kind: 'date', op: 'gte', value: '2026-03-30T00:00:00Z' },
      { kind: 'date', op: 'lt', value: '2026-05-11T00:00:00Z' },
    ])

    expect(within(cell('2026-04-02')).getByRole('button', { name: 'Open Rent' })).toBeInTheDocument()
    expect(within(cell('2026-04-10')).getByRole('button', { name: 'Open Rome' })).toBeInTheDocument()
    expect(within(cell('2026-04-17')).getByRole('button', { name: 'Open Rome' })).toBeInTheDocument()
    expect(within(cell('2026-04-20')).getAllByRole('button', { name: 'Open Birthday' })).toHaveLength(1)

    const rent = screen.getByRole('button', { name: 'Open Rent' })
    const rome = within(cell('2026-04-10')).getByRole('button', { name: 'Open Rome' })
    const bday = screen.getByRole('button', { name: 'Open Birthday' })
    const colours = new Set([rent.className, rome.className, bday.className])
    expect(colours.size).toBe(3)
    const legend = screen.getByRole('list', { name: 'Databases' })
    expect(within(legend).getByText('Bills')).toBeInTheDocument()
    expect(within(legend).getByText('Trips')).toBeInTheDocument()

    // A chip opens its entry, whichever of its dates was clicked.
    fireEvent.click(within(cell('2026-04-17')).getByRole('button', { name: 'Open Rome' }))
    expect(navigateMock).toHaveBeenCalledWith('/page/e-rome')
  })

  it('asks where to create on an empty day, offering only writable databases and their date columns', async () => {
    vi.mocked(queryAcrossDatabases).mockResolvedValue(answer([]))
    vi.mocked(createEntry).mockResolvedValue({ id: 'new-1' } as never)
    const onCreated = renderView()
    await waitFor(() => expect(cell('2026-04-22')).toBeInTheDocument())
    await waitFor(() => expect(queryAcrossDatabases).toHaveBeenCalled())

    fireEvent.click(cell('2026-04-22'))
    const dialog = await screen.findByRole('dialog')
    const choices = within(dialog).getAllByRole('button').filter((b) => b.textContent !== 'Close')
    const labels = choices.map((b) => b.textContent)
    expect(labels).toEqual(expect.arrayContaining(['BillsDue', 'TripsLeaves', 'TripsReturns']))
    expect(labels.some((l) => l?.startsWith('Family'))).toBe(false)

    fireEvent.click(within(dialog).getByRole('button', { name: /Trips\s*Returns/ }))
    await waitFor(() =>
      expect(createEntry).toHaveBeenCalledWith('db-trips', { values: { Returns: '2026-04-22T00:00:00Z' } }),
    )
    await waitFor(() => expect(navigateMock).toHaveBeenCalledWith('/page/new-1'))
    expect(onCreated).toHaveBeenCalledWith({ id: 'new-1' })
  })

  it('shows an entry added elsewhere without reloading', async () => {
    vi.mocked(queryAcrossDatabases).mockResolvedValue(answer([]))
    renderView()
    await waitFor(() => expect(queryAcrossDatabases).toHaveBeenCalledTimes(1))

    vi.mocked(queryAcrossDatabases).mockResolvedValue(
      answer([match('e-new', 'Dentist', 'db-bills', 'Due', '2026-04-24T00:00:00Z', 'is-deadline')]),
    )
    act(() =>
      pushEvent({ id: 'e-new', eventType: 'INSERT', blockType: 'page', parentId: 'db-bills', collectionId: 'db-bills' }),
    )
    expect(await within(cell('2026-04-24')).findByRole('button', { name: 'Open Dentist' })).toBeInTheDocument()
  })

  it('explains how to put a database on the calendar when none is', async () => {
    vi.mocked(listGlobalQuerySources).mockResolvedValue([])
    vi.mocked(queryAcrossDatabases).mockResolvedValue(answer([]))
    renderView()
    expect(await screen.findByText(/mark it as a deadline or\s+an event/)).toBeInTheDocument()
    expect(screen.queryByRole('grid')).not.toBeInTheDocument()
  })
})

describe('GlobalCalendarView with external calendars', () => {
  it('shows external events read-only, in their own colour, over every day they cover', async () => {
    vi.mocked(queryAcrossDatabases).mockResolvedValue(
      answer([match('e-rent', 'Rent', 'db-bills', 'Due', '2026-04-02T00:00:00Z', 'is-deadline')]),
    )
    vi.mocked(listExternalEvents).mockResolvedValue({
      calendars: [{ id: 'cal-work', name: 'Work' }],
      events: [
        externalEvent('conf', 'Conference', '2026-04-14T00:00:00Z', '2026-04-17T00:00:00Z', true),
        externalEvent('review', 'Review', '2026-04-08T12:00:00Z', '2026-04-08T13:00:00Z', false),
      ],
      truncated: false,
    })
    renderView()
    await screen.findByRole('button', { name: 'Open Rent' })
    const legend = screen.getByRole('list', { name: 'Databases' })
    expect(within(legend).getByText('Work (external)')).toBeInTheDocument()

    // Asked with a day of slack around the visible grid.
    expect(listExternalEvents).toHaveBeenLastCalledWith('2026-03-29T00:00:00Z', '2026-05-12T00:00:00Z')

    // An all-day event spanning three days shows on each, not on the
    // exclusive end day.
    for (const day of ['2026-04-14', '2026-04-15', '2026-04-16']) {
      expect(within(cell(day)).getByRole('button', { name: 'Open Conference' })).toBeInTheDocument()
    }
    expect(within(cell('2026-04-17')).queryByRole('button', { name: 'Open Conference' })).toBeNull()
    const review = within(cell('2026-04-08')).getByRole('button', { name: 'Open Review' })
    expect(review.className).not.toBe(screen.getByRole('button', { name: 'Open Rent' }).className)

    // A click shows the details, it opens no page.
    fireEvent.click(review)
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).getByText('Review')).toBeInTheDocument()
    expect(within(dialog).getByText('Main street')).toBeInTheDocument()
    expect(within(dialog).getByText(/Read-only/)).toBeInTheDocument()
    expect(navigateMock).not.toHaveBeenCalled()
  })

  it('never offers an external calendar as a place to create an entry', async () => {
    vi.mocked(listGlobalQuerySources).mockResolvedValue([])
    vi.mocked(queryAcrossDatabases).mockResolvedValue(answer([]))
    vi.mocked(listExternalEvents).mockResolvedValue({
      calendars: [{ id: 'cal-work', name: 'Work' }],
      events: [],
      truncated: false,
    })
    renderView()
    // Only an external calendar: the calendar shows, not the empty state.
    await waitFor(() => expect(cell('2026-04-22')).toBeInTheDocument())
    expect(screen.queryByText(/mark it as a deadline/)).toBeNull()

    fireEvent.click(cell('2026-04-22'))
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(createEntry).not.toHaveBeenCalled()
  })

  it('still shows the databases when external calendars fail to load', async () => {
    vi.mocked(queryAcrossDatabases).mockResolvedValue(
      answer([match('e-rent', 'Rent', 'db-bills', 'Due', '2026-04-02T00:00:00Z', 'is-deadline')]),
    )
    vi.mocked(listExternalEvents).mockRejectedValue(new Error('boom'))
    renderView()
    expect(await screen.findByRole('button', { name: 'Open Rent' })).toBeInTheDocument()
    // A network failure shows the screen's own text, not the raw error.
    expect(await screen.findByText('Failed to load external calendars')).toBeInTheDocument()
  })
})

describe('GlobalCalendarView on a phone', () => {
  let restore: () => void
  beforeEach(() => {
    restore = stubViewport(true)
  })
  afterEach(() => restore())

  it('lists the month by day and opens an entry', async () => {
    vi.mocked(queryAcrossDatabases).mockResolvedValue(
      answer([
        match('e-rome', 'Rome', 'db-trips', 'Leaves', '2026-04-10T00:00:00Z'),
        match('e-rent', 'Rent', 'db-bills', 'Due', '2026-04-02T00:00:00Z', 'is-deadline'),
      ]),
    )
    renderView()
    const rent = await screen.findByRole('button', { name: /Rent/ })
    expect(screen.queryByRole('grid')).not.toBeInTheDocument()
    const rome = screen.getByRole('button', { name: /Rome/ })
    expect(rent.compareDocumentPosition(rome) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    // The month only, not the grid's neighbouring weeks.
    const q = vi.mocked(queryAcrossDatabases).mock.calls.at(-1)![0]
    expect(q.conditions?.[0].value).toBe('2026-04-01T00:00:00Z')
    expect(q.conditions?.[1].value).toBe('2026-05-01T00:00:00Z')

    fireEvent.click(rome)
    expect(navigateMock).toHaveBeenCalledWith('/page/e-rome')
  })

  it.each([
    ['a plain day', '2026-04-10T00:00:00Z', '2026-04-12T00:00:00Z'],
    ['an event with a time, which it keeps', '2026-04-10T07:25:00Z', '2026-04-12T07:25:00Z'],
  ])('moves %s to another day from the long-press menu, in a writable database', async (_, from, to) => {
    vi.mocked(queryAcrossDatabases).mockResolvedValue(
      answer([match('e-rome', 'Rome', 'db-trips', 'Returns', from)]),
    )
    vi.mocked(updateEntryValues).mockResolvedValue({} as never)
    renderView()
    const rome = await screen.findByRole('button', { name: /Rome/ })
    fireEvent.touchStart(rome, { touches: [{ clientX: 5, clientY: 5 }] })
    act(() => {
      vi.advanceTimersByTime(600)
    })
    fireEvent.touchEnd(rome)
    // The hold opens the entry menu, not the page.
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Move to another day' }))
    expect(navigateMock).not.toHaveBeenCalled()

    const sheet = await screen.findByRole('dialog', { name: 'Move Rome' })
    const move = within(sheet).getByRole('button', { name: 'Move' })
    expect(move).toBeDisabled()
    fireEvent.change(within(sheet).getByLabelText('New day'), { target: { value: '2026-04-12' } })
    fireEvent.click(move)
    await waitFor(() =>
      expect(updateEntryValues).toHaveBeenCalledWith('e-rome', {
        Returns: to,
      }),
    )
  })

  it('never offers to move a protected date, even in a writable database', async () => {
    vi.mocked(queryAcrossDatabases).mockResolvedValue(
      answer([{ ...match('e-pass', 'Passport', 'db-trips', 'Returns', '2026-04-10T00:00:00Z'), protected: true }]),
    )
    renderView()
    fireEvent.contextMenu(await screen.findByRole('button', { name: /Passport/ }))
    expect(screen.queryByRole('menuitem', { name: 'Move to another day' })).not.toBeInTheDocument()
  })

  it('keeps a short tap as open, and never offers a move in a read-only database', async () => {
    vi.mocked(queryAcrossDatabases).mockResolvedValue(
      answer([match('e-bday', 'Birthday', 'db-shared', 'On', '2026-04-20T00:00:00Z')]),
    )
    renderView()
    const bday = await screen.findByRole('button', { name: /Birthday/ })
    // Nothing to offer on this row: no menu, the browser keeps its own.
    fireEvent.contextMenu(bday)
    expect(screen.queryByRole('menu')).not.toBeInTheDocument()
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    fireEvent.click(bday)
    expect(navigateMock).toHaveBeenCalledWith('/page/e-bday')
  })
})
