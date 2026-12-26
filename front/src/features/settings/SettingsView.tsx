import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react'
import { useLocation, useNavigate } from 'react-router'
import { useTranslation } from 'react-i18next'
import { useDocumentTitle } from '@/lib/documentTitle'
import { ScrollText } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { listAuditEvents } from '@/lib/api'
import type { Block } from '@/lib/types'
import { useIsMobile } from '@/hooks/use-is-mobile'
import { scrollIntoStrip } from '@/lib/scrollIntoStrip'
import { PasskeysPanel } from '@/features/auth/PasskeysPanel'
import { ProtectionPanel } from '@/features/protection/ProtectionPanel'
import { DevicesPanel } from '@/features/devices/DevicesPanel'
import { BackupPanel } from '@/features/backups/BackupPanel'
import { ImportDataPanel } from '@/features/import/ImportDataPanel'
import { ExportDataPanel } from '@/features/export/ExportDataPanel'
import { RebuildIndexPanel } from '@/features/semantic-index/RebuildIndexPanel'
import { CalendarAppsPanel } from '@/features/calendar-apps/CalendarAppsPanel'
import { OfflinePanel } from '@/features/offline/OfflinePanel'
import { LanguagePicker } from '@/components/LanguagePicker'
import { ThemePicker } from '@/components/ThemePicker'
import { HouseholdPanel } from '@/features/household/HouseholdPanel'
import { DebugModeToggle } from '@/features/debug/DebugModeToggle'
import { AssistantPanel } from '@/features/assistant/AssistantPanel'
import { AgentsPanel } from '@/features/agents/AgentsPanel'
import { PluginsPanel } from '@/features/plugins/PluginsPanel'
import { MailboxesPanel } from '@/features/mail/MailboxesPanel'

interface Section {
  id: string
  title: string
  render: () => ReactNode
}

interface Group {
  title: string
  sections: Section[]
}

/**
 * platform/gather-settings — every administration screen on one
 * scrolling page, with a table of contents that jumps to a section.
 * `/settings#devices` deep-links to a section; the hash follows the
 * table of contents (replaced, not pushed, so Back leaves the page).
 */
export function SettingsView({ pages }: { pages: Block[] }) {
  const { t } = useTranslation(['settings', 'household'])
  useDocumentTitle(t('title'))
  const navigate = useNavigate()
  const { hash, key } = useLocation()
  const isMobile = useIsMobile()
  const scrollRef = useRef<HTMLDivElement>(null)
  /** The arrival already scrolled to, and a jump being recorded. */
  const honouredRef = useRef<string | null>(null)
  const jumpingRef = useRef(false)
  // The audit log is for administrators only. The server is the judge:
  // the section appears once a one-row read of the log succeeds (anyone
  // else gets 404). `null` while the probe is in flight.
  const [auditAllowed, setAuditAllowed] = useState<boolean | null>(null)
  const [active, setActive] = useState<string>('passkeys')

  useEffect(() => {
    let cancelled = false
    listAuditEvents({ limit: 1 })
      .then(() => !cancelled && setAuditAllowed(true))
      .catch(() => !cancelled && setAuditAllowed(false))
    return () => {
      cancelled = true
    }
  }, [])

  const groups: Group[] = [
    {
      title: t('groups.account'),
      sections: [
        { id: 'passkeys', title: t('sections.passkeys'), render: () => <PasskeysPanel /> },
        { id: 'protection', title: t('sections.protection'), render: () => <ProtectionPanel /> },
        { id: 'devices', title: t('sections.devices'), render: () => <DevicesPanel pages={pages} /> },
        { id: 'household', title: t('household:section.title'), render: () => <HouseholdPanel /> },
        { id: 'assistant', title: t('sections.assistant'), render: () => <AssistantPanel /> },
        { id: 'agents', title: t('sections.agents'), render: () => <AgentsPanel /> },
        { id: 'language', title: t('sections.language'), render: () => <LanguagePicker showHint saveToAccount /> },
        { id: 'theme', title: t('sections.theme'), render: () => <ThemePicker /> },
      ],
    },
    {
      title: t('groups.data'),
      sections: [
        { id: 'backups', title: t('sections.backups'), render: () => <BackupPanel /> },
        { id: 'import', title: t('sections.import'), render: () => <ImportDataPanel /> },
        { id: 'export', title: t('sections.export'), render: () => <ExportDataPanel /> },
        { id: 'search-index', title: t('sections.searchIndex'), render: () => <RebuildIndexPanel /> },
        { id: 'offline', title: t('sections.offline'), render: () => <OfflinePanel pages={pages} /> },
      ],
    },
    {
      title: t('groups.calendars'),
      sections: [{ id: 'calendar-apps', title: t('sections.calendarApps'), render: () => <CalendarAppsPanel /> }],
    },
    {
      // capture/sync-mailboxes — the person's own mailboxes, read-only.
      title: t('groups.mail'),
      sections: [{ id: 'mails', title: t('sections.mailboxes'), render: () => <MailboxesPanel /> }],
    },
  ]
  if (auditAllowed) {
    groups.push({
      title: t('groups.security'),
      sections: [
        {
          id: 'audit-log',
          title: t('sections.auditLog'),
          render: () => (
            <div className="space-y-3">
              <p className="text-sm text-muted-foreground">
                {t('auditLog.intro')}
              </p>
              <Button variant="outline" onClick={() => navigate('/audit')}>
                <ScrollText size={14} aria-hidden />
                {t('auditLog.open')}
              </Button>
            </div>
          ),
        },
      ],
    })
  }
  if (auditAllowed) {
    groups[groups.length - 1].sections.push({ id: 'plugins', title: t('sections.plugins'), render: () => <PluginsPanel /> })
  }
  // platform/report-ui-feedback — the Debug button, per device.
  groups.push({
    title: t('groups.developer'),
    sections: [{ id: 'debug-mode', title: t('sections.debugMode'), render: () => <DebugModeToggle /> }],
  })
  const sectionIds = groups.flatMap((g) => g.sections.map((s) => s.id)).join(',')

  const scrollTo = useCallback((id: string, smooth: boolean) => {
    const el = document.getElementById(id)
    if (!el) return false
    // jsdom has no scrollIntoView.
    el.scrollIntoView?.({ behavior: smooth ? 'smooth' : 'auto', block: 'start' })
    setActive(id)
    return true
  }, [])

  const handleJump = (id: string) => {
    scrollTo(id, true)
    jumpingRef.current = true
    navigate({ hash: id }, { replace: true })
  }

  // Honour the hash on arrival. The view is a lazy chunk, so the browser
  // has already given up looking for the anchor. `#audit-log` waits for
  // the admin probe to put the section on the page.
  // A link to another section while already here (the command palette) is a
  // new arrival; a jump from the table of contents has scrolled already.
  useEffect(() => {
    if (honouredRef.current === key) return
    if (jumpingRef.current) {
      jumpingRef.current = false
      honouredRef.current = key
      return
    }
    const id = hash.replace(/^#/, '')
    if (!id) {
      honouredRef.current = key
      return
    }
    if (scrollTo(id, false) || auditAllowed !== null) honouredRef.current = key
  }, [hash, key, auditAllowed, scrollTo])

  // Highlight the section at the top of the scroll area.
  useEffect(() => {
    const root = scrollRef.current
    if (!root || typeof IntersectionObserver === 'undefined') return
    const observer = new IntersectionObserver(
      (entries) => {
        const visible = entries.filter((e) => e.isIntersecting)
        if (visible.length === 0) return
        visible.sort((a, b) => a.boundingClientRect.top - b.boundingClientRect.top)
        setActive(visible[0].target.id)
      },
      { root, rootMargin: '0px 0px -70% 0px' },
    )
    for (const id of sectionIds.split(',')) {
      const el = document.getElementById(id)
      if (el) observer.observe(el)
    }
    return () => observer.disconnect()
  }, [sectionIds])

  // Phone: the table of contents is one sideways strip with no visible
  // scrollbar. Keep the highlighted link inside it as the page scrolls,
  // moving the strip only (never the page, never focus).
  const stripRef = useRef<HTMLUListElement>(null)
  useEffect(() => {
    const strip = stripRef.current
    const link = strip?.querySelector<HTMLElement>('[aria-current="location"]')
    const item = link?.closest('li')
    if (strip && item) scrollIntoStrip(strip, item)
  }, [active, isMobile])

  const toc = (
    <nav aria-label={t('toc.ariaLabel')}>
      {isMobile ? (
        <ul
          ref={stripRef}
          className="flex gap-1 overflow-x-auto overflow-y-hidden whitespace-nowrap scrollbar-hide"
        >
          {groups.flatMap((g) =>
            g.sections.map((s) => (
              <li key={s.id}>
                <TocLink section={s} active={active === s.id} onJump={handleJump} />
              </li>
            )),
          )}
        </ul>
      ) : (
        <div className="space-y-4">
          {groups.map((g) => (
            <div key={g.title}>
              <p className="px-2 pb-1 text-xs font-medium uppercase tracking-wide text-muted-foreground">
                {g.title}
              </p>
              <ul className="space-y-0.5">
                {g.sections.map((s) => (
                  <li key={s.id}>
                    <TocLink section={s} active={active === s.id} onJump={handleJump} />
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </div>
      )}
    </nav>
  )

  return (
    <div ref={scrollRef} className="relative flex-1 overflow-y-auto">
      {isMobile && (
        <div className="sticky top-0 z-10 border-b border-border bg-background px-4 py-2">{toc}</div>
      )}
      <div className="flex gap-12 px-4 py-8 max-md:pb-24 md:px-24 md:py-12">
        {!isMobile && <aside className="sticky top-8 w-44 shrink-0 self-start">{toc}</aside>}
        <div className="min-w-0 max-w-3xl flex-1">
          <h1 className="text-3xl font-bold tracking-tight text-foreground">{t('title')}</h1>
          {groups.map((g) => (
            <div key={g.title} className="mt-10">
              <h2 className="text-xs font-medium uppercase tracking-wide text-muted-foreground">
                {g.title}
              </h2>
              {g.sections.map((s) => (
                <section
                  key={s.id}
                  id={s.id}
                  aria-labelledby={`${s.id}-title`}
                  className="mt-4 scroll-mt-16 rounded-md border border-border p-4 md:scroll-mt-12"
                >
                  <h3 id={`${s.id}-title`} className="mb-3 text-lg font-semibold text-foreground">
                    {s.title}
                  </h3>
                  {s.render()}
                </section>
              ))}
            </div>
          ))}
        </div>
      </div>
    </div>
  )
}

function TocLink({
  section,
  active,
  onJump,
}: {
  section: Section
  active: boolean
  onJump: (id: string) => void
}) {
  return (
    <a
      href={`#${section.id}`}
      onClick={(e) => {
        e.preventDefault()
        onJump(section.id)
      }}
      aria-current={active ? 'location' : undefined}
      className={`block rounded-md px-2 py-1 text-sm hover:bg-muted pointer-coarse:min-h-11 pointer-coarse:py-2.5 ${
        active ? 'bg-muted font-medium text-foreground' : 'text-muted-foreground'
      }`}
    >
      {section.title}
    </a>
  )
}
