import { useTranslation } from 'react-i18next'
import { apiErrorMessage } from '@/lib/errorMessages'
import { formatBytes, formatDuration, formatNumber, formatRelativeTime } from '@/lib/format'
import {
  parseLivePanel,
  useLive,
  type LiveData,
  type LiveDeploy,
  type LiveDownload,
  type LiveDownloads,
  type LiveJellyfin,
  type LiveMinecraft,
  type LiveMusic,
  type LiveNetbird,
  type LivePanel,
  type LiveServer,
  type LiveService,
  type LiveStream,
} from '@/lib/live'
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
  return <LivePanelBody panel={panel} w={entry.w} h={entry.h} />
}

function Note({ children, alert = false }: { children: React.ReactNode; alert?: boolean }) {
  return (
    <p role={alert ? 'alert' : undefined} className="text-sm text-muted-foreground">
      {children}
    </p>
  )
}

function LivePanelBody({ panel, w, h }: { panel: LivePanel; w: number; h: number }) {
  const { t } = useTranslation('dashboard')
  const live = useLive()
  if (live.status === 'loading') return <Note>{t('live.loading')}</Note>
  if (live.status === 'failed') {
    return <Note alert>{apiErrorMessage(live.error, 'dashboard') ?? t('live.failed')}</Note>
  }
  return panelBody(panel, live.data, w === 1, w === 1 || h <= 2) ?? <Note>{t('live.empty')}</Note>
}

/**
 * null when the collector does not send this panel. As on an iPhone, the
 * size decides what is shown: a panel that comes down to one number keeps
 * only that when `narrow`, a list or a set of gauges keeps the essential
 * when `short`; more room gives the detail.
 */
function panelBody(panel: LivePanel, data: LiveData, narrow: boolean, short: boolean): React.ReactNode {
  switch (panel) {
    case 'services':
      return short ? <ServicesGlance services={data.services} /> : <Services services={data.services} />
    case 'minecraft':
      return data.minecraft && (narrow ? <MinecraftGlance server={data.minecraft} /> : <Minecraft server={data.minecraft} />)
    case 'jellyfin':
      return data.jellyfin && (narrow ? <JellyfinGlance server={data.jellyfin} /> : <Jellyfin server={data.jellyfin} />)
    case 'netbird':
      return data.netbird && (narrow ? <NetbirdGlance network={data.netbird} /> : <Netbird network={data.netbird} />)
    case 'downloads':
      return data.downloads && (short ? <DownloadsGlance downloads={data.downloads} /> : <Downloads downloads={data.downloads} />)
    case 'music':
      return data.music && (narrow ? <MusicGlance music={data.music} /> : <Music music={data.music} />)
    case 'deploys':
      return data.deploys && (short ? <DeploysGlance deploys={data.deploys} /> : <Deploys deploys={data.deploys} />)
    case 'server':
      return data.server && (short ? <ServerGlance server={data.server} /> : <Server server={data.server} />)
  }
}

/** One number, what it counts, one line of detail; the whole of it opens
 *  the app. */
function Glance({
  url,
  value,
  unit,
  detail,
  alert = false,
}: {
  url: string | null
  /** null when the app is off: `unit` says so. */
  value: number | null
  unit: string
  detail?: string
  alert?: boolean
}) {
  const content = (
    <>
      {value !== null && <span className="text-3xl font-semibold tabular-nums">{formatNumber(value)}</span>}
      {/* Read out as two words. */}{' '}
      <span className="block truncate text-xs text-muted-foreground">{unit}</span>
      {detail && (
        <span className={cn('block truncate text-xs', alert ? 'font-medium text-destructive' : 'font-medium')}>
          {detail}
        </span>
      )}
    </>
  )
  const className = 'flex h-full min-w-0 flex-col justify-end rounded'
  return url ? (
    <a href={url} target="_blank" rel="noreferrer" className={cn(className, LINK)}>
      {content}
    </a>
  ) : (
    <div className={className}>{content}</div>
  )
}

/** The state in one line, red when something is wrong. */
function Summary({ alert, children }: { alert: boolean; children: React.ReactNode }) {
  return (
    <p className={cn('text-xs', alert ? 'font-medium text-destructive' : 'text-muted-foreground')}>{children}</p>
  )
}

const GLANCE_ROWS = 3

/** The first lines of a list, then how many are left out. */
function GlanceRows({ rows, total }: { rows: { name: string; url?: string | null; state: React.ReactNode; alert: boolean }[]; total: number }) {
  const { t } = useTranslation('dashboard')
  const more = total - Math.min(rows.length, GLANCE_ROWS)
  return (
    <ul className="flex flex-col gap-2">
      {rows.slice(0, GLANCE_ROWS).map((r, i) => (
        <li key={i} className="flex items-baseline justify-between gap-2">
          {r.url ? (
            <a href={r.url} target="_blank" rel="noreferrer" className={cn('truncate font-medium', LINK)}>
              {r.name}
            </a>
          ) : (
            <span className="truncate font-medium">{r.name}</span>
          )}
          <span className={cn('shrink-0 text-xs', r.alert ? 'font-medium text-destructive' : 'text-muted-foreground')}>
            {r.state}
          </span>
        </li>
      ))}
      {more > 0 && <li className="text-xs text-muted-foreground">{t('live.minecraft.more', { count: more })}</li>}
    </ul>
  )
}

function Column({ children }: { children: React.ReactNode }) {
  return <div className="flex h-full flex-col gap-3 overflow-y-auto text-sm">{children}</div>
}

function BigCount({ value, children }: { value: number; children: React.ReactNode }) {
  return (
    <p>
      <span className="text-3xl font-semibold tabular-nums">{formatNumber(value)}</span>{' '}
      <span className="text-xs text-muted-foreground">{children}</span>
    </p>
  )
}

function OpenLink({ url, children }: { url: string | null; children: React.ReactNode }) {
  if (!url) return null
  return (
    <a
      href={url}
      target="_blank"
      rel="noreferrer"
      className={cn('mt-auto self-start text-xs text-muted-foreground underline', LINK)}
    >
      {children}
    </a>
  )
}

function Bar({ label, percent, alert = false }: { label: string; percent: number; alert?: boolean }) {
  return (
    <div
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={percent}
      className="h-1.5 overflow-hidden rounded-full bg-muted"
    >
      <div className={cn('h-full', alert ? 'bg-destructive' : 'bg-primary')} style={{ width: `${percent}%` }} />
    </div>
  )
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

function ServicesGlance({ services }: { services: LiveService[] }) {
  const { t } = useTranslation('dashboard')
  if (services.length === 0) return <Note>{t('live.empty')}</Note>
  const down = services.filter((s) => s.status === 'down').length
  return (
    <Column>
      <Summary alert={down > 0}>
        {down > 0 ? t('live.services.down', { count: down }) : t('live.services.allUp')}
      </Summary>
      <ul className="my-auto grid grid-cols-5 gap-x-1 gap-y-2">
        {services.map((s) => (
          <li key={s.name} className="min-w-0">
            <ServiceIcon service={s} />
          </li>
        ))}
      </ul>
    </Column>
  )
}

function ServiceIcon({ service: s }: { service: LiveService }) {
  const { t } = useTranslation('dashboard')
  const content = (
    <>
      <ServiceLogo service={s} />
      <span className="w-full truncate text-center text-xs">{s.name}</span>
      {s.status !== 'up' && <span className="w-full truncate text-center text-xs">{t(`live.status.${s.status}`)}</span>}
    </>
  )
  const className = cn(
    'flex flex-col items-center gap-1 rounded-md p-1',
    s.status === 'down' && 'bg-destructive/10 font-medium text-destructive',
    s.status === 'slow' && 'bg-warning/15 font-medium',
  )
  return s.url ? (
    <a href={s.url} target="_blank" rel="noreferrer" className={cn(className, LINK)}>
      {content}
    </a>
  ) : (
    <div className={className}>{content}</div>
  )
}

function ServiceLogo({ service: s }: { service: LiveService }) {
  return s.icon ? (
    <img src={s.icon} alt="" className="size-8 shrink-0 object-contain" />
  ) : (
    <span aria-hidden className="flex size-8 shrink-0 items-center justify-center rounded bg-background text-sm font-medium">
      {s.name.charAt(0)}
    </span>
  )
}

function ServiceTile({ service: s }: { service: LiveService }) {
  const { t } = useTranslation('dashboard')
  const content = (
    <>
      <ServiceLogo service={s} />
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
          <BigCount value={server.playersOnline}>
            {t('live.minecraft.players', { count: server.playersOnline, max: server.playersMax })}
          </BigCount>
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

function MinecraftGlance({ server: s }: { server: LiveMinecraft }) {
  const { t } = useTranslation('dashboard')
  return (
    <Glance
      url={s.url}
      value={s.online ? s.playersOnline : null}
      unit={
        s.online
          ? t('live.minecraft.players', { count: s.playersOnline, max: s.playersMax })
          : t('live.minecraft.offline')
      }
      detail={s.players.join(', ') || s.title}
    />
  )
}

function Jellyfin({ server }: { server: LiveJellyfin }) {
  const { t } = useTranslation('dashboard')
  const playing = server.streams.filter((s) => !s.paused).length
  return (
    <Column>
      {!server.online ? (
        <Note>{t('live.jellyfin.offline')}</Note>
      ) : server.streams.length === 0 ? (
        <Note>{t('live.jellyfin.nobody')}</Note>
      ) : (
        <>
          <p className="text-xs text-muted-foreground">{t('live.jellyfin.playing', { count: playing })}</p>
          <ul className="flex flex-col gap-3">
            {/* One person may play the same thing twice: the place is the key. */}
            {server.streams.map((s, i) => (
              <li key={i}>
                <Stream stream={s} />
              </li>
            ))}
          </ul>
        </>
      )}
      <OpenLink url={server.url}>{t('live.jellyfin.open')}</OpenLink>
    </Column>
  )
}

function JellyfinGlance({ server: { online, url, streams } }: { server: LiveJellyfin }) {
  const { t } = useTranslation('dashboard')
  const playing = streams.filter((s) => !s.paused)
  return (
    <Glance
      url={url}
      value={online ? playing.length : null}
      unit={online ? t('live.jellyfin.playingUnit', { count: playing.length }) : t('live.jellyfin.offline')}
      detail={playing.map((s) => [s.user, s.title].filter(Boolean).join(' · ')).join(', ')}
    />
  )
}

function Stream({ stream: s }: { stream: LiveStream }) {
  const { t } = useTranslation('dashboard')
  const percent = s.duration > 0 ? Math.min(100, Math.round((s.position / s.duration) * 100)) : null
  return (
    <div className={cn('flex flex-col gap-1', s.paused && 'opacity-70')}>
      <span className="truncate font-medium">{s.title}</span>
      {s.detail && <span className="truncate text-xs text-muted-foreground">{s.detail}</span>}
      {percent !== null && <Bar label={t('live.jellyfin.progress', { title: s.title })} percent={percent} />}
      <span className="flex flex-wrap gap-x-1.5 text-xs text-muted-foreground">
        <span>{[s.user, s.device].filter(Boolean).join(' · ')}</span>
        {s.paused && <span>· {t('live.jellyfin.paused')}</span>}
        <span className={cn(s.mode === 'video' && 'font-medium text-foreground')}>
          · {t(`live.jellyfin.mode.${s.mode}`)}
        </span>
      </span>
    </div>
  )
}

function Netbird({ network }: { network: LiveNetbird }) {
  const { t } = useTranslation('dashboard')
  const down = network.serversDown
  return (
    <Column>
      {network.online ? (
        <>
          <BigCount value={network.people.length}>{t('live.netbird.people', { count: network.people.length })}</BigCount>
          <ul className="flex flex-col gap-1">
            {network.people.map((p) => (
              <li key={p.name} className="flex justify-between gap-2">
                <span className="truncate">{p.name}</span>
                <span className="truncate text-xs text-muted-foreground" title={p.devices.join(', ')}>
                  {p.devices.length === 1 ? p.devices[0] : t('live.netbird.devices', { count: p.devices.length })}
                </span>
              </li>
            ))}
          </ul>
          <p className={cn('text-xs', down.length > 0 ? 'font-medium text-destructive' : 'text-muted-foreground')}>
            {down.length > 0
              ? t('live.netbird.serversDown', { count: down.length, names: down.join(', ') })
              : t('live.netbird.serversUp', { count: network.servers })}
          </p>
        </>
      ) : (
        <Note>{t('live.netbird.offline')}</Note>
      )}
      <OpenLink url={network.url}>{t('live.netbird.open')}</OpenLink>
    </Column>
  )
}

function NetbirdGlance({ network: n }: { network: LiveNetbird }) {
  const { t } = useTranslation('dashboard')
  const down = n.serversDown
  return (
    <Glance
      url={n.url}
      value={n.online ? n.people.length : null}
      unit={n.online ? t('live.netbird.people', { count: n.people.length }) : t('live.netbird.offline')}
      detail={
        down.length > 0
          ? t('live.netbird.serversDown', { count: down.length, names: down.join(', ') })
          : n.people.map((p) => p.name).join(', ')
      }
      alert={down.length > 0}
    />
  )
}

function Downloads({ downloads: d }: { downloads: LiveDownloads }) {
  const { t } = useTranslation('dashboard')
  return (
    <Column>
      <DownloadsStatus downloads={d} />
      <ul className="flex flex-col gap-3">
        {d.items.map((item, i) => (
          <li key={i}>
            <Download item={item} />
          </li>
        ))}
      </ul>
      {d.requests > 0 && <p className="font-medium">{t('live.downloads.requests', { count: d.requests })}</p>}
      <div className="mt-auto flex flex-wrap gap-x-3">
        {d.apps.map((a) => (
          <OpenLink key={a.name} url={a.url}>
            {a.name}
          </OpenLink>
        ))}
      </div>
    </Column>
  )
}

/** The app that is silent, then how many downloads and how many are stuck. */
function DownloadsStatus({ downloads: d }: { downloads: LiveDownloads }) {
  const { t } = useTranslation('dashboard')
  const silent = d.apps.filter((a) => !a.online).map((a) => a.name)
  return (
    <>
      {silent.length > 0 && (
        <p className="text-xs font-medium text-destructive">
          {t('live.downloads.silent', { count: silent.length, names: silent.join(', ') })}
        </p>
      )}
      {d.total > 0 ? (
        <p className="text-xs text-muted-foreground">
          {t('live.downloads.total', { count: d.total })}
          {d.stuck > 0 && (
            <span className="font-medium text-destructive"> · {t('live.downloads.stuck', { count: d.stuck })}</span>
          )}
        </p>
      ) : (
        silent.length === 0 && <Note>{t('live.downloads.none')}</Note>
      )}
    </>
  )
}

function DownloadsGlance({ downloads: d }: { downloads: LiveDownloads }) {
  const { t } = useTranslation('dashboard')
  const seerr = d.apps.find((a) => a.name === 'Seerr')?.url
  const requests = t('live.downloads.requests', { count: d.requests })
  return (
    <Column>
      <DownloadsStatus downloads={d} />
      <GlanceRows
        total={d.total}
        rows={d.items.map((item) => ({
          name: [item.title, item.detail].filter(Boolean).join(' · '),
          state: <DownloadState item={item} />,
          alert: item.state === 'stuck',
        }))}
      />
      {d.requests > 0 && (
        <p className="text-xs font-medium">
          {seerr ? (
            <a href={seerr} target="_blank" rel="noreferrer" className={cn('underline', LINK)}>
              {requests}
            </a>
          ) : (
            requests
          )}
        </p>
      )}
    </Column>
  )
}

function DownloadState({ item }: { item: LiveDownload }) {
  const { t } = useTranslation('dashboard')
  return item.state === 'downloading' && item.left > 0
    ? formatDuration(item.left)
    : t(`live.downloads.state.${item.state}`)
}

function Download({ item }: { item: LiveDownload }) {
  const { t } = useTranslation('dashboard')
  const stuck = item.state === 'stuck'
  return (
    <div className="flex flex-col gap-1">
      <span className="flex justify-between gap-2">
        <span className="truncate font-medium">{[item.title, item.detail].filter(Boolean).join(' · ')}</span>
        <span className={cn('shrink-0 text-xs', stuck ? 'font-medium text-destructive' : 'text-muted-foreground')}>
          <DownloadState item={item} />
        </span>
      </span>
      <Bar label={t('live.downloads.progress', { title: item.title })} percent={item.percent} alert={stuck} />
    </div>
  )
}

function Music({ music }: { music: LiveMusic }) {
  const { t } = useTranslation('dashboard')
  return (
    <Column>
      {music.online ? (
        <>
          <BigCount value={music.waiting}>{t('live.music.waiting', { count: music.waiting })}</BigCount>
          {music.current.length > 0 && (
            <ul className="flex flex-col gap-1" aria-label={t('live.music.current')}>
              {music.current.map((c, i) => (
                <li key={i} className="truncate">
                  {[c.title, c.artist].filter(Boolean).join(' · ')}
                </li>
              ))}
            </ul>
          )}
          <ul className="flex flex-col gap-1 border-t border-border pt-2 text-xs text-muted-foreground">
            {music.exits.map((e) => (
              <li key={e.name} className="flex justify-between gap-2">
                <span>{e.name === 'direct' ? t('live.music.direct') : e.name}</span>
                <span>{e.rest > 0 ? t('live.music.resting', { time: formatDuration(e.rest) }) : t('live.music.ready')}</span>
              </li>
            ))}
          </ul>
        </>
      ) : (
        <Note>{t('live.music.offline')}</Note>
      )}
      <OpenLink url={music.url}>{t('live.music.open')}</OpenLink>
    </Column>
  )
}

function MusicGlance({ music: m }: { music: LiveMusic }) {
  const { t } = useTranslation('dashboard')
  return (
    <Glance
      url={m.url}
      value={m.online ? m.waiting : null}
      unit={m.online ? t('live.music.waiting', { count: m.waiting }) : t('live.music.offline')}
      detail={m.current.map((c) => [c.title, c.artist].filter(Boolean).join(' · ')).join(', ')}
    />
  )
}

function Deploys({ deploys }: { deploys: LiveDeploy[] }) {
  const { t } = useTranslation('dashboard')
  if (deploys.length === 0) return <Note>{t('live.empty')}</Note>
  return (
    <Column>
      <ul className="flex flex-col gap-2.5">
        {deploys.map((d) => (
          <li key={d.name}>
            <span className="flex justify-between gap-2">
              <span className="truncate font-medium">{d.name}</span>
              <span
                className={cn(
                  'shrink-0 text-xs',
                  d.state === 'failed' ? 'font-medium text-destructive' : 'text-muted-foreground',
                  (d.state === 'deferred' || d.state === 'drift') && 'font-medium text-foreground',
                )}
              >
                {t(`live.deploys.state.${d.state}`)}
              </span>
            </span>
            {d.at > 0 && (
              <span className="flex gap-1.5 text-xs text-muted-foreground">
                <span className="shrink-0">{formatRelativeTime(d.at)}</span>
                {d.url ? (
                  <a href={d.url} target="_blank" rel="noreferrer" className={cn('truncate underline', LINK)}>
                    {d.subject || d.commit}
                  </a>
                ) : (
                  <span className="truncate">{d.subject || d.commit}</span>
                )}
              </span>
            )}
          </li>
        ))}
      </ul>
    </Column>
  )
}

/** What needs a look comes first, then the most recent. */
const DEPLOY_ORDER = ['failed', 'drift', 'deferred', 'unknown', 'ok'] as const

function DeploysGlance({ deploys }: { deploys: LiveDeploy[] }) {
  const { t } = useTranslation('dashboard')
  if (deploys.length === 0) return <Note>{t('live.empty')}</Note>
  const rank = (d: LiveDeploy) => DEPLOY_ORDER.indexOf(d.state)
  const sorted = [...deploys].sort((a, b) => rank(a) - rank(b) || b.at - a.at)
  return (
    <Column>
      <Summary alert={deploys.some((d) => d.state === 'failed')}>
        {t('live.deploys.upToDate', {
          count: deploys.filter((d) => d.state === 'ok').length,
          total: deploys.length,
        })}
      </Summary>
      <GlanceRows
        total={deploys.length}
        rows={sorted.map((d) => ({
          name: d.name,
          url: d.url,
          state: d.state === 'ok' && d.at > 0 ? formatRelativeTime(d.at) : t(`live.deploys.state.${d.state}`),
          alert: d.state === 'failed',
        }))}
      />
    </Column>
  )
}

/** Above this share of the last minute spent waiting for a disk, everything feels slow. */
const IO_WAIT_HIGH = 25

const share = (part: number, total: number) => (total > 0 ? Math.min(100, Math.round((part / total) * 100)) : 0)

function ServerGlance({ server: s }: { server: LiveServer }) {
  const { t } = useTranslation('dashboard')
  const stopped = s.guests.filter((g) => !g.running).map((g) => g.name)
  const wrong = [
    s.disks.some((d) => !d.healthy) && t('live.server.diskErrors'),
    stopped.length > 0 && t('live.server.stopped', { count: stopped.length, names: stopped.join(', ') }),
    s.ioWait >= IO_WAIT_HIGH && t('live.server.ioWaitShort'),
  ].filter(Boolean)
  return (
    <Column>
      <Summary alert={wrong.length > 0}>
        {wrong.join(' · ') || t('live.server.uptime', { time: formatDuration(s.uptime) })}
      </Summary>
      <div className="my-auto flex flex-wrap justify-around gap-2">
        <Ring label={t('live.server.cpu')} percent={s.cpu} />
        <Ring label={t('live.server.memory')} percent={share(s.memory.used, s.memory.total)} />
        {s.disks.map((d) => (
          <Ring
            key={d.name}
            label={t(`live.server.diskShort.${d.name}`)}
            percent={share(d.used, d.total)}
            alert={!d.healthy}
          />
        ))}
      </div>
    </Column>
  )
}

/** A share as a ring, like the batteries of an iPhone. */
function Ring({ label, percent, alert = false }: { label: string; percent: number; alert?: boolean }) {
  return (
    <div className="flex flex-col items-center gap-1">
      <div
        role="progressbar"
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent}
        className="relative flex size-16 items-center justify-center"
      >
        <svg viewBox="0 0 36 36" aria-hidden className="absolute inset-0 -rotate-90 fill-none stroke-[3.5]">
          <circle cx="18" cy="18" r="16" className="stroke-border" />
          {/* A round cap would draw a dot at 0. */}
          {percent > 0 && (
            <circle
              cx="18"
              cy="18"
              r="16"
              pathLength={100}
              strokeDasharray={`${percent} 100`}
              strokeLinecap="round"
              className={alert ? 'stroke-destructive' : 'stroke-primary'}
            />
          )}
        </svg>
        <span className="text-sm font-medium tabular-nums">{formatNumber(percent / 100, { style: 'percent' })}</span>
      </div>
      <span className="text-xs">{label}</span>
    </div>
  )
}

function Server({ server: s }: { server: LiveServer }) {
  const { t } = useTranslation('dashboard')
  const stopped = s.guests.filter((g) => !g.running).map((g) => g.name)
  return (
    <Column>
      <p className="text-xs text-muted-foreground">{t('live.server.uptime', { time: formatDuration(s.uptime) })}</p>
      <Gauge label={t('live.server.cpu')} percent={s.cpu} note={t('live.server.cores', { count: s.cores })} />
      <Gauge
        label={t('live.server.memory')}
        percent={share(s.memory.used, s.memory.total)}
        note={t('live.server.of', { used: formatBytes(s.memory.used), total: formatBytes(s.memory.total) })}
      />
      {s.disks.map((d) => (
        <Gauge
          key={d.name}
          label={t(`live.server.disk.${d.name}`)}
          percent={share(d.used, d.total)}
          note={
            d.healthy
              ? t('live.server.of', { used: formatBytes(d.used), total: formatBytes(d.total) })
              : t('live.server.diskErrors')
          }
          alert={!d.healthy}
        />
      ))}
      <Gauge
        label={t('live.server.ioWait')}
        percent={s.ioWait}
        note={s.ioWait >= IO_WAIT_HIGH ? t('live.server.ioWaitHigh') : ''}
        alert={s.ioWait >= IO_WAIT_HIGH}
      />
      <p className={cn('text-xs', stopped.length > 0 ? 'font-medium text-destructive' : 'text-muted-foreground')}>
        {stopped.length > 0
          ? t('live.server.stopped', { count: stopped.length, names: stopped.join(', ') })
          : t('live.server.guests', { count: s.guests.length })}
      </p>
    </Column>
  )
}

function Gauge({ label, percent, note, alert = false }: { label: string; percent: number; note: string; alert?: boolean }) {
  return (
    <div className="flex flex-col gap-1">
      <span className="flex justify-between gap-2">
        <span>{label}</span>
        <span className="tabular-nums">{formatNumber(percent / 100, { style: 'percent' })}</span>
      </span>
      <Bar label={label} percent={percent} alert={alert} />
      {note && (
        <span className={cn('text-xs', alert ? 'font-medium text-destructive' : 'text-muted-foreground')}>{note}</span>
      )}
    </div>
  )
}
