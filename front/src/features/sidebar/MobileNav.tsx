import { Home, PanelLeft, Plus, Search } from 'lucide-react'
import type { ReactNode } from 'react'

interface MobileNavProps {
  /** True when the current screen is the home dashboard. */
  onHome: boolean
  onGoHome: () => void
  onOpenSearch: () => void
  onCreatePage: () => void
  onToggleSidebar: () => void
}

/**
 * `dashboards/set-home-screen` — bottom navigation on narrow screens
 * (hidden from `md` up, where the sidebar carries the same entries).
 * Dashboard is deliberately the FIRST tab: home is one tap away from
 * every screen. Mounted only by `<Layout>`, so the chromeless routes
 * (wall, share, login) never show it.
 */
export function MobileNav({
  onHome,
  onGoHome,
  onOpenSearch,
  onCreatePage,
  onToggleSidebar,
}: MobileNavProps) {
  return (
    <nav
      aria-label="Mobile navigation"
      className="fixed inset-x-0 bottom-0 z-20 flex border-t border-border bg-background pb-[env(safe-area-inset-bottom)] md:hidden"
    >
      <Tab label="Dashboard" active={onHome} onClick={onGoHome}>
        <Home size={20} />
      </Tab>
      <Tab label="Search" onClick={onOpenSearch}>
        <Search size={20} />
      </Tab>
      <Tab label="New" onClick={onCreatePage}>
        <Plus size={20} />
      </Tab>
      <Tab label="Menu" onClick={onToggleSidebar}>
        <PanelLeft size={20} />
      </Tab>
    </nav>
  )
}

function Tab({
  label,
  active = false,
  onClick,
  children,
}: {
  label: string
  active?: boolean
  onClick: () => void
  children: ReactNode
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-current={active ? 'page' : undefined}
      className={`flex h-14 flex-1 flex-col items-center justify-center gap-0.5 text-xs ${
        active ? 'text-foreground' : 'text-muted-foreground'
      }`}
    >
      {children}
      <span>{label}</span>
    </button>
  )
}
