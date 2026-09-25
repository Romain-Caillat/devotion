import { useLocation } from 'react-router'
import {
  Database,
  FileText,
  Home,
  LayoutDashboard,
  PanelLeft,
  Plus,
  Search,
  Trash2,
} from 'lucide-react'
import type { ComponentType } from 'react'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'

/**
 * Height the bottom navigation takes from the viewport, safe area
 * included. The main content area reserves exactly this much at its
 * bottom so the last row of a list is never hidden behind the bar.
 */
export const MOBILE_NAV_INSET = 'calc(4rem + env(safe-area-inset-bottom))'

interface MobileNavProps {
  /** The page drawer (the sidebar, on a phone) is currently open. */
  pagesOpen: boolean
  /**
   * `dashboards/set-home-screen` — the current screen is home (the
   * home dashboard, or `/` when there is none yet).
   */
  homeActive: boolean
  /** Go to the home dashboard (resolved by `<Layout>`). */
  onGoHome: () => void
  onOpenPages: () => void
  onOpenSearch: () => void
  onOpenTrash: () => void
  onCreatePage: () => void
  onCreateDatabase: () => void
  onCreateDashboard: () => void
}

/**
 * `platform/adapt-mobile-layout` — phone chrome. Replaces the always-on
 * sidebar with a bottom bar reachable by the thumb (Home, Pages, Search,
 * Trash) and a floating "create" button that opens a bottom sheet.
 *
 * `dashboards/set-home-screen` — Home is deliberately the FIRST tab and
 * opens the home dashboard: home is one tap away from every screen.
 *
 * Only mounted by `<Layout>` below the `md` breakpoint (see
 * `useIsMobile`), so desktop never carries a second copy of these
 * controls and the chromeless routes (wall, share, login) never show it.
 */
export function MobileNav({
  pagesOpen,
  homeActive,
  onGoHome,
  onOpenPages,
  onOpenSearch,
  onOpenTrash,
  onCreatePage,
  onCreateDatabase,
  onCreateDashboard,
}: MobileNavProps) {
  const { pathname } = useLocation()
  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger
          aria-label="Create"
          className="fixed z-40 flex size-14 items-center justify-center rounded-full bg-primary text-primary-foreground shadow-lg focus:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2"
          style={{
            bottom: `calc(${MOBILE_NAV_INSET} + 1rem)`,
            right: 'calc(1rem + env(safe-area-inset-right))',
          }}
        >
          <Plus size={24} aria-hidden />
        </DropdownMenuTrigger>
        <DropdownMenuContent sheet side="top" align="end">
          <DropdownMenuItem onClick={onCreatePage}>
            <FileText size={16} className="mr-2" />
            New page
          </DropdownMenuItem>
          <DropdownMenuItem onClick={onCreateDatabase}>
            <Database size={16} className="mr-2" />
            New database
          </DropdownMenuItem>
          <DropdownMenuItem onClick={onCreateDashboard}>
            <LayoutDashboard size={16} className="mr-2" />
            New dashboard
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      <nav
        aria-label="Main navigation"
        className="fixed inset-x-0 bottom-0 z-40 flex border-t border-border bg-background"
        style={{
          height: MOBILE_NAV_INSET,
          paddingBottom: 'env(safe-area-inset-bottom)',
          paddingLeft: 'env(safe-area-inset-left)',
          paddingRight: 'env(safe-area-inset-right)',
        }}
      >
        <NavButton label="Home" icon={Home} active={homeActive && !pagesOpen} onClick={onGoHome} />
        <NavButton label="Pages" icon={PanelLeft} active={pagesOpen} onClick={onOpenPages} />
        <NavButton label="Search" icon={Search} active={false} onClick={onOpenSearch} />
        <NavButton
          label="Trash"
          icon={Trash2}
          active={pathname.startsWith('/trash') && !pagesOpen}
          onClick={onOpenTrash}
        />
      </nav>
    </>
  )
}

function NavButton({
  label,
  icon: Icon,
  active,
  onClick,
}: {
  label: string
  icon: ComponentType<{ size?: number; 'aria-hidden'?: boolean }>
  active: boolean
  onClick: () => void
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-current={active ? 'page' : undefined}
      className={`flex min-h-11 flex-1 flex-col items-center justify-center gap-0.5 text-xs focus:outline-none focus-visible:bg-muted ${
        active ? 'text-foreground' : 'text-muted-foreground'
      }`}
    >
      <Icon size={20} aria-hidden />
      {label}
    </button>
  )
}
