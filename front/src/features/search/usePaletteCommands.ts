import { useTranslation } from 'react-i18next'
import {
  CalendarDays,
  Database,
  FilePlus,
  FileText,
  Home,
  LayoutDashboard,
  Link,
  ListChecks,
  ListFilter,
  Mail,
  Monitor,
  Moon,
  PanelLeft,
  Settings,
  Star,
  Sun,
  Trash2,
} from 'lucide-react'
import { toast } from 'sonner'
import { isMac } from '@/lib/isMac'
import { publicOrigin } from '@/lib/serverOrigin'
import { setThemeChoice } from '@/lib/theme'
import { blockRoutePath, type Block } from '@/lib/types'
import { SETTINGS_SECTIONS } from './settingsSections'
import type { PaletteCommand } from './SearchPalette'

interface Options {
  /** The open page, database, dashboard or view, when it is in the tree. */
  here: Block | undefined
  isFavorite: (id: string) => boolean
  onToggleFavorite: (id: string) => void
  navigate: (path: string) => void
  onGoHome: () => void
  /** Mails and tasks belong to a person's own device. */
  ownDevice: boolean
  onCreatePage: () => void
  onCreateDatabase: () => void
  onCreateDashboard: () => void
  onCreateView: () => void
  onAddDocument: () => void
  /** Omitted on a phone, where the sidebar is a drawer. */
  onToggleSidebar?: () => void
  sidebarCollapsed: boolean
}

/** What Cmd+K can do besides finding a page. Nothing destructive: a slip
 *  on Enter must cost nothing. */
export function usePaletteCommands(o: Options): PaletteCommand[] {
  const { t } = useTranslation(['search', 'sidebar', 'settings', 'household', 'common', 'documents'])
  const { here, navigate } = o
  const create = t('palette.keywords.create')
  const go = t('palette.keywords.go')
  const commands: PaletteCommand[] = []

  if (here) {
    commands.push(
      {
        id: 'favorite',
        group: 'here',
        icon: Star,
        label: o.isFavorite(here.id) ? t('sidebar:item.removeFavorite') : t('sidebar:item.addFavorite'),
        stays: true,
        run: () => o.onToggleFavorite(here.id),
      },
      {
        id: 'copy-link',
        group: 'here',
        icon: Link,
        label: t('sidebar:item.copyLink'),
        keywords: t('palette.keywords.copyLink'),
        stays: true,
        run: async () => {
          try {
            await navigator.clipboard.writeText(`${publicOrigin()}${blockRoutePath(here)}`)
            toast.success(t('common:status.linkCopied'))
          } catch {
            toast.error(t('palette.command.linkFailed'))
          }
        },
      },
    )
    if (here.type === 'dashboard') {
      commands.push({
        id: 'wall',
        group: 'here',
        icon: Monitor,
        label: t('sidebar:item.wallMode'),
        run: () => navigate(`/wall/${here.id}`),
      })
    }
  }

  commands.push(
    { id: 'new-page', group: 'create', icon: FileText, label: t('common:create.page'), keywords: create, run: o.onCreatePage },
    { id: 'new-database', group: 'create', icon: Database, label: t('common:create.database'), keywords: create, run: o.onCreateDatabase },
    { id: 'new-dashboard', group: 'create', icon: LayoutDashboard, label: t('common:create.dashboard'), keywords: create, run: o.onCreateDashboard },
    { id: 'new-view', group: 'create', icon: ListFilter, label: t('sidebar:create.view'), keywords: create, run: o.onCreateView },
    { id: 'new-document', group: 'create', icon: FilePlus, label: t('documents:entry.add'), keywords: create, run: o.onAddDocument },
    { id: 'home', group: 'go', icon: Home, label: t('sidebar:nav.home'), keywords: go, run: o.onGoHome },
    { id: 'calendar', group: 'go', icon: CalendarDays, label: t('sidebar:nav.calendar'), keywords: go, run: () => navigate('/calendar') },
  )
  if (o.ownDevice) {
    commands.push(
      { id: 'tasks', group: 'go', icon: ListChecks, label: t('sidebar:nav.tasks'), keywords: go, run: () => navigate('/tasks') },
      { id: 'mails', group: 'go', icon: Mail, label: t('sidebar:nav.mail'), keywords: go, run: () => navigate('/mails') },
    )
  }
  commands.push(
    { id: 'trash', group: 'go', icon: Trash2, label: t('sidebar:nav.trash'), keywords: go, run: () => navigate('/trash') },
    {
      id: 'settings',
      group: 'go',
      icon: Settings,
      label: t('palette.command.settings'),
      keywords: `${go} ${t('palette.keywords.settings')}`,
      run: () => navigate('/settings'),
    },
    ...SETTINGS_SECTIONS.map(
      ({ id, title }): PaletteCommand => ({
        id: `settings-${id}`,
        group: 'go',
        icon: Settings,
        label: t('palette.command.settingsSection', { section: t(title) }),
        keywords: `${go} ${t('palette.keywords.settings')}`,
        whenTyped: true,
        run: () => navigate(`/settings#${id}`),
      }),
    ),
  )

  const dark = document.documentElement.classList.contains('dark')
  commands.push({
    id: 'theme',
    group: 'app',
    icon: dark ? Sun : Moon,
    label: dark ? t('palette.command.themeLight') : t('palette.command.themeDark'),
    keywords: t('palette.keywords.theme'),
    stays: true,
    run: () => setThemeChoice(dark ? 'light' : 'dark'),
  })
  if (o.onToggleSidebar) {
    commands.push({
      id: 'sidebar',
      group: 'app',
      icon: PanelLeft,
      label: o.sidebarCollapsed ? t('sidebar:toggle.open') : t('sidebar:toggle.collapse'),
      keywords: t('palette.keywords.sidebar'),
      shortcut: isMac() ? t('palette.shortcut.sidebarMac') : t('palette.shortcut.sidebarOther'),
      stays: true,
      run: o.onToggleSidebar,
    })
  }
  return commands
}
