import { useTranslation } from 'react-i18next'
import { apiErrorMessage } from '@/lib/errorMessages'
import { formatNumber } from '@/lib/format'
import { parseLivePanel, useLive, type LiveMinecraft, type LivePanel, type LiveService } from '@/lib/live'
import type { WidgetLayoutEntry } from '@/lib/types'
import { cn } from '@/lib/utils'

const LINK = 'hover:underline focus:outline-none focus-visible:ring-2 focus-visible:ring-ring'

/**
 * dashboards/live-widgets — one panel of the live collector, asked again
 * every 15 seconds while on screen. A wall or a restricted device never
 * asks: the server only answers an administrator.
 */
export function LiveWidgetBody({ entry, unavailable = false }: { entry: WidgetLayoutEntry; unavailable?: boolean }) {
  const { t } = useTranslation('dashboard')
  const panel = parseLivePanel(entry.config)
  if (unavailable) return <Note>{t('live.unavailable')}</Note>
  if (!panel) return <Note>{t('live.unknownPanel')}</Note>
  return <LivePanelBody panel={panel} />
}

function Note({ children, alert = false }: { children: React.ReactNode; alert?: boolean }) {
  return (
    <p role={alert ? 'alert' : undefined} className="text-sm text-muted-foreground">
      {children}
    </p>
  )
}

function LivePanelBody({ panel }: { panel: LivePanel }) {
  const { t } = useTranslation('dashboard')
  const live = useLive()
  if (live.status === 'loading') return <Note>{t('live.loading')}</Note>
  if (live.status === 'failed') {
    return <Note alert>{apiErrorMessage(live.error, 'dashboard') ?? t('live.failed')}</Note>
  }
  if (panel === 'services') return <Services services={live.data.services} />
  return live.data.minecraft ? <Minecraft server={live.data.minecraft} /> : <Note>{t('live.empty')}</Note>
}

function Services({ services }: { services: LiveService[] }) {
  const { t } = useTranslation('dashboard')
  if (services.length === 0) return <Note>{t('live.empty')}</Note>
  const down = services.filter((s) => s.status === 'down').length
  return (
    <div className="flex h-full flex-col gap-2 overflow-y-auto">
      <p className={cn('text-xs', down > 0 ? 'font-medium text-destructive' : 'text-muted-foreground')}>
        {down > 0 ? t('live.services.down', { count: down }) : t('live.services.allUp')}
      </p>
      <ul className="grid grid-cols-[repeat(auto-fill,minmax(10rem,1fr))] gap-2">
        {services.map((s) => (
          <li key={s.name}>
            <ServiceTile service={s} />
          </li>
        ))}
      </ul>
    </div>
  )
}

function ServiceTile({ service: s }: { service: LiveService }) {
  const { t } = useTranslation('dashboard')
  const content = (
    <>
      {s.icon ? (
        <img src={s.icon} alt="" className="size-8 shrink-0 object-contain" />
      ) : (
        <span
          aria-hidden
          className="flex size-8 shrink-0 items-center justify-center rounded bg-background text-sm font-medium"
        >
          {s.name.charAt(0)}
        </span>
      )}
      <span className="min-w-0">
        <span className="block truncate text-sm font-medium">{s.name}</span>
        <span
          className={cn(
            'block truncate text-xs',
            s.status === 'down' ? 'font-medium text-destructive' : 'text-muted-foreground',
            s.status === 'slow' && 'font-medium text-foreground',
          )}
        >
          {t(`live.status.${s.status}`)}
          {s.ms !== null && ` · ${t('live.ms', { value: formatNumber(s.ms) })}`}
        </span>
      </span>
    </>
  )
  const className = cn(
    'flex min-h-14 items-center gap-2.5 rounded-md bg-muted px-3 py-2',
    s.status === 'down' && 'bg-destructive/10',
    s.status === 'slow' && 'bg-warning/15',
  )
  return s.url ? (
    <a href={s.url} target="_blank" rel="noreferrer" className={cn(className, LINK)}>
      {content}
    </a>
  ) : (
    <div className={className}>{content}</div>
  )
}

function Minecraft({ server }: { server: LiveMinecraft }) {
  const { t } = useTranslation('dashboard')
  const unnamed = server.playersOnline - server.players.length
  return (
    <div className="flex h-full flex-col gap-2 overflow-y-auto text-sm">
      {server.online ? (
        <>
          <p>
            <span className="text-3xl font-semibold tabular-nums">{formatNumber(server.playersOnline)}</span>{' '}
            <span className="text-xs text-muted-foreground">
              {t('live.minecraft.players', { count: server.playersOnline, max: server.playersMax })}
            </span>
          </p>
          <ul className="flex flex-col gap-1">
            {server.players.map((name) => (
              <li key={name} className="truncate">
                {name}
              </li>
            ))}
            {server.players.length > 0 && unnamed > 0 && (
              <li className="text-muted-foreground">{t('live.minecraft.more', { count: unnamed })}</li>
            )}
          </ul>
        </>
      ) : (
        <Note>{t('live.minecraft.offline')}</Note>
      )}
      <div className="mt-auto flex flex-col gap-0.5 border-t border-border pt-2 text-xs text-muted-foreground">
        {server.title && <span className="truncate font-medium text-foreground">{server.title}</span>}
        <span className="break-all">{server.address}</span>
        {server.url && (
          <a href={server.url} target="_blank" rel="noreferrer" className={cn('self-start underline', LINK)}>
            {t('live.minecraft.open')}
          </a>
        )}
      </div>
    </div>
  )
}
