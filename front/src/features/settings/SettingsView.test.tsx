import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { Link, MemoryRouter, Route, Routes, useLocation } from 'react-router'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ApiError, listAuditEvents } from '@/lib/api'
import { SETTINGS_SECTIONS } from '@/features/search/settingsSections'
import { SettingsView } from './SettingsView'

vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return { ApiError: actual.ApiError, listAuditEvents: vi.fn() }
})

// Each panel has its own tests; here they are stand-ins so only the
// page itself (table of contents, admin gating, hash) is under test.
vi.mock('@/features/auth/PasskeysPanel', () => ({ PasskeysPanel: () => <p>passkeys panel</p> }))
vi.mock('@/features/protection/ProtectionPanel', () => ({ ProtectionPanel: () => <p>protection panel</p> }))
vi.mock('@/features/devices/DevicesPanel', () => ({ DevicesPanel: () => <p>devices panel</p> }))
vi.mock('@/features/household/HouseholdPanel', () => ({ HouseholdPanel: () => <p>household panel</p> }))
vi.mock('@/features/assistant/AssistantPanel', () => ({ AssistantPanel: () => <p>assistant panel</p> }))
vi.mock('@/features/agents/AgentsPanel', () => ({ AgentsPanel: () => <p>agents panel</p> }))
vi.mock('@/features/backups/BackupPanel', () => ({ BackupPanel: () => <p>backup panel</p> }))
vi.mock('@/features/import/ImportDataPanel', () => ({ ImportDataPanel: () => <p>import panel</p> }))
vi.mock('@/features/export/ExportDataPanel', () => ({ ExportDataPanel: () => <p>export panel</p> }))
vi.mock('@/features/semantic-index/RebuildIndexPanel', () => ({
  RebuildIndexPanel: () => <p>index panel</p>,
}))
vi.mock('@/features/offline/OfflinePanel', () => ({ OfflinePanel: () => <p>offline panel</p> }))
vi.mock('@/features/calendar-apps/CalendarAppsPanel', () => ({
  CalendarAppsPanel: () => <p>calendar apps panel</p>,
}))
vi.mock('@/features/mail/MailboxesPanel', () => ({ MailboxesPanel: () => <p>mailboxes panel</p> }))

const viewport = vi.hoisted(() => ({ mobile: false }))
vi.mock('@/hooks/use-is-mobile', () => ({ useIsMobile: () => viewport.mobile }))

function Where() {
  const { pathname, hash } = useLocation()
  return <p data-testid="where">{pathname + hash}</p>
}

function renderSettings(entry = '/settings') {
  return render(
    <MemoryRouter initialEntries={[entry]}>
      <Routes>
        <Route path="/settings" element={<SettingsView pages={[]} />} />
        <Route path="/audit" element={<p>audit view</p>} />
      </Routes>
      <Where />
      <Link to="/settings#theme">from the palette</Link>
    </MemoryRouter>,
  )
}

describe('SettingsView', () => {
  beforeEach(() => {
    vi.mocked(listAuditEvents).mockReset()
    viewport.mobile = false
  })

  it('shows every section on one page, each reachable from the table of contents', async () => {
    vi.mocked(listAuditEvents).mockRejectedValue(new ApiError('Not found', 'NOT_FOUND', undefined, 404))
    renderSettings()
    for (const text of [
      'passkeys panel',
      'devices panel',
      'household panel',
      'agents panel',
      'backup panel',
      'import panel',
      'export panel',
      'index panel',
      'offline panel',
      'calendar apps panel',
      'mailboxes panel',
    ]) {
      expect(screen.getByText(text)).toBeInTheDocument()
    }
    const toc = screen.getByRole('navigation', { name: 'Settings sections' })
    fireEvent.click(within(toc).getByRole('link', { name: 'Devices' }))
    expect(screen.getByTestId('where')).toHaveTextContent('/settings#devices')
    expect(within(toc).getByRole('link', { name: 'Devices' })).toHaveAttribute('aria-current', 'location')
    // capture/sync-mailboxes — Settings › Mail, reachable by its own address.
    fireEvent.click(within(toc).getByRole('link', { name: 'Mailboxes' }))
    expect(screen.getByTestId('where')).toHaveTextContent('/settings#mails')
  })

  it('hides the audit log from non-administrators', async () => {
    vi.mocked(listAuditEvents).mockRejectedValue(new ApiError('Not found', 'NOT_FOUND', undefined, 404))
    renderSettings()
    await waitFor(() => expect(listAuditEvents).toHaveBeenCalled())
    expect(screen.queryByRole('link', { name: 'Audit log' })).toBeNull()
    expect(screen.queryByText('Security')).toBeNull()
  })

  it('offers the audit log to an administrator', async () => {
    vi.mocked(listAuditEvents).mockResolvedValue({ entries: [], nextCursor: null })
    renderSettings()
    expect(await screen.findByRole('link', { name: 'Audit log' })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: /open the audit log/i }))
    expect(await screen.findByText('audit view')).toBeInTheDocument()
  })

  it('opens on the section named in the address', async () => {
    vi.mocked(listAuditEvents).mockResolvedValue({ entries: [], nextCursor: null })
    const scrolled: string[] = []
    const before = Element.prototype.scrollIntoView
    Element.prototype.scrollIntoView = function (this: Element) {
      scrolled.push(this.id)
    }
    try {
      renderSettings('/settings#audit-log')
      await waitFor(() => expect(scrolled).toContain('audit-log'))
    } finally {
      Element.prototype.scrollIntoView = before
    }
  })

  it('goes to each section the command palette names, even when already here', async () => {
    vi.mocked(listAuditEvents).mockRejectedValue(new ApiError('Not found', 'NOT_FOUND', undefined, 404))
    const { container } = renderSettings('/settings#backups')
    const here = [...container.querySelectorAll('section[id]')].map((s) => s.id)
    expect(SETTINGS_SECTIONS.map((s) => s.id).sort()).toEqual(here.sort())
    const scrolled = vi.spyOn(Element.prototype, 'scrollIntoView')
    fireEvent.click(screen.getByRole('link', { name: 'from the palette' }))
    expect(scrolled.mock.instances.map((el) => (el as unknown as Element).id)).toEqual(['theme'])
    // The table of contents scrolls once, smoothly: arriving adds nothing.
    scrolled.mockClear()
    fireEvent.click(screen.getByRole('link', { name: 'Devices' }))
    expect(scrolled).toHaveBeenCalledExactlyOnceWith({ behavior: 'smooth', block: 'start' })
    scrolled.mockRestore()
  })

  it('on a phone, the strip hides its scrollbar and keeps the active link in view', () => {
    vi.mocked(listAuditEvents).mockRejectedValue(new ApiError('Not found', 'NOT_FOUND', undefined, 404))
    viewport.mobile = true
    renderSettings()
    const toc = screen.getByRole('navigation', { name: 'Settings sections' })
    const strip = within(toc).getByRole('list')
    expect(strip).toHaveClass('overflow-x-auto', 'overflow-y-hidden', 'scrollbar-hide')

    // jsdom has no layout: a 100px strip, each link in a 100px slot.
    Object.defineProperty(strip, 'clientWidth', { configurable: true, value: 100 })
    strip.getBoundingClientRect = () => ({ left: 0, width: 100 }) as DOMRect
    within(strip)
      .getAllByRole('listitem')
      .forEach((li, i) => {
        li.getBoundingClientRect = () => ({ left: i * 100 - strip.scrollLeft, width: 100 }) as DOMRect
      })
    const slot = within(strip)
      .getAllByRole('link')
      .findIndex((a) => a.textContent === 'Backups')
    expect(slot).toBeGreaterThan(0)
    fireEvent.click(within(toc).getByRole('link', { name: 'Backups' }))
    // The strip scrolls just enough to show that slot.
    expect(strip.scrollLeft).toBe(slot * 100)
  })
})
