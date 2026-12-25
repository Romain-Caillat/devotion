import { useCallback, useEffect, useId, useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { ItemMenuItem } from '@/components/ui/item-menu'
import { Textarea } from '@/components/ui/textarea'
import { SettingsItemRow } from '@/features/settings/SettingsItemRow'
import { apiErrorMessage } from '@/lib/errorMessages'
import {
  addPlugin,
  approvePlugin,
  getPluginOffer,
  listPlugins,
  pluginText,
  removePlugin,
  type Plugin,
  type PluginManifest,
  type PluginText,
} from '@/lib/plugins'

/**
 * plugins/validate-permissions — the household's plugins: add one, read
 * what it asks for, approve it, remove it.
 */
export function PluginsPanel() {
  const { t, i18n } = useTranslation('plugins')
  const say = (value: PluginText) => pluginText(value, i18n.language)
  const [plugins, setPlugins] = useState<Plugin[] | null>(null)
  const [adding, setAdding] = useState(false)
  const [offered, setOffered] = useState<{ plugin: Plugin; manifest: PluginManifest } | null>(null)
  const [removing, setRemoving] = useState<Plugin | null>(null)
  const [busy, setBusy] = useState(false)

  const load = useCallback(async () => {
    try {
      setPlugins(await listPlugins())
    } catch (e) {
      toast.error(apiErrorMessage(e, 'plugins') ?? t('loadFailed'))
    }
  }, [t])
  useEffect(() => {
    void load()
  }, [load])

  const nameOf = (p: Plugin) => (p.manifest ? say(p.manifest.name) : p.url)

  /** One request at a time; true when it went through. */
  const attempt = async (what: () => Promise<unknown>) => {
    setBusy(true)
    try {
      await what()
      return true
    } catch (e) {
      toast.error(apiErrorMessage(e, 'plugins') ?? t('requestFailed'))
      return false
    } finally {
      setBusy(false)
    }
  }

  const review = (plugin: Plugin) =>
    attempt(async () => {
      const offer = await getPluginOffer(plugin.id)
      if (offer.approved) toast.success(t('upToDate', { name: say(offer.manifest.name) }))
      else setOffered({ plugin, manifest: offer.manifest })
    })

  const approve = async () => {
    if (!offered) return
    const done = await attempt(() => approvePlugin(offered.plugin.id, offered.manifest))
    // Refused: most likely the plugin offers something else by now.
    // Either way what is on screen is no longer the question.
    setOffered(null)
    if (done) toast.success(t('approved', { name: say(offered.manifest.name) }))
    await load()
  }

  const remove = async () => {
    if (!removing) return
    if (await attempt(() => removePlugin(removing.id))) {
      toast.success(t('removed', { name: nameOf(removing) }))
      setRemoving(null)
      await load()
    }
  }

  return (
    <div className="flex flex-col gap-3">
      <p className="text-sm text-muted-foreground">{t('intro')}</p>
      {plugins?.length === 0 && <p className="text-sm">{t('empty')}</p>}
      {plugins && plugins.length > 0 && (
        <ul className="flex flex-col gap-2" aria-label={t('listLabel')}>
          {plugins.map((p) => (
            <li key={p.id}>
              <SettingsItemRow
                name={nameOf(p)}
                detail={p.manifest ? say(p.manifest.description) : t('waiting')}
                busy={busy}
                primary={
                  <Button variant="outline" size="sm" disabled={busy} onClick={() => void review(p)}>
                    {p.manifest ? t('check') : t('review')}
                  </Button>
                }
                menuItems={<ItemMenuItem onClick={() => setRemoving(p)}>{t('remove')}</ItemMenuItem>}
              />
            </li>
          ))}
        </ul>
      )}
      {adding ? (
        <AddForm
          onCancel={() => setAdding(false)}
          onAdded={(p) => {
            setAdding(false)
            void load()
            void review(p)
          }}
        />
      ) : (
        <div>
          <Button size="sm" onClick={() => setAdding(true)}>
            {t('add')}
          </Button>
        </div>
      )}

      <AlertDialog open={offered !== null} onOpenChange={(open) => !open && !busy && setOffered(null)}>
        <AlertDialogContent>
          {offered && (
            <>
              <AlertDialogHeader>
                <AlertDialogTitle>{t('approve.title', { name: say(offered.manifest.name) })}</AlertDialogTitle>
                <AlertDialogDescription>
                  {offered.plugin.manifest ? t('approve.changed') : say(offered.manifest.description)}
                </AlertDialogDescription>
              </AlertDialogHeader>
              <div className="flex flex-col gap-3 text-sm">
                <Declared title={t('approve.panels')} items={offered.manifest.panels.map((p) => say(p.title))} />
                <Declared
                  title={t('approve.actions')}
                  items={offered.manifest.actions.map((a) => say(a.label))}
                  none={t('approve.noActions')}
                />
                <p className="text-muted-foreground">{t('approve.data')}</p>
              </div>
              <AlertDialogFooter>
                <AlertDialogCancel disabled={busy}>{t('cancel')}</AlertDialogCancel>
                <AlertDialogAction onClick={() => void approve()} disabled={busy}>
                  {t('approve.confirm')}
                </AlertDialogAction>
              </AlertDialogFooter>
            </>
          )}
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog open={removing !== null} onOpenChange={(open) => !open && !busy && setRemoving(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{removing && t('removeTitle', { name: nameOf(removing) })}</AlertDialogTitle>
            <AlertDialogDescription>{t('removeDescription')}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={busy}>{t('cancel')}</AlertDialogCancel>
            <AlertDialogAction onClick={() => void remove()} disabled={busy}>
              {t('remove')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}

function Declared({ title, items, none }: { title: string; items: string[]; none?: string }) {
  return (
    <div>
      <p className="font-medium">{title}</p>
      {items.length === 0 ? (
        <p>{none}</p>
      ) : (
        <ul className="list-disc pl-5">
          {items.map((item, i) => (
            <li key={i}>{item}</li>
          ))}
        </ul>
      )}
    </div>
  )
}

function AddForm({ onCancel, onAdded }: { onCancel: () => void; onAdded: (plugin: Plugin) => void }) {
  const { t } = useTranslation('plugins')
  const ids = { url: useId(), token: useId(), certificate: useId() }
  const [url, setUrl] = useState('')
  const [token, setToken] = useState('')
  const [certificate, setCertificate] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const submit = async (e: FormEvent) => {
    e.preventDefault()
    setBusy(true)
    setError(null)
    try {
      onAdded(
        await addPlugin({
          url: url.trim(),
          token: token.trim(),
          ...(certificate.trim() && { certificate: certificate.trim() }),
        }),
      )
    } catch (err) {
      setError(apiErrorMessage(err, 'plugins') ?? t('requestFailed'))
      setBusy(false)
    }
  }

  return (
    <form
      className="flex flex-col gap-3 rounded-md border border-border p-3 text-sm"
      onSubmit={submit}
      noValidate
      aria-label={t('add')}
    >
      <div className="flex flex-col gap-1">
        <label htmlFor={ids.url} className="font-medium">
          {t('form.url')}
        </label>
        <Input
          id={ids.url}
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          inputMode="url"
          autoComplete="off"
        />
      </div>
      <div className="flex flex-col gap-1">
        <label htmlFor={ids.token} className="font-medium">
          {t('form.token')}
        </label>
        <Input
          id={ids.token}
          type="password"
          value={token}
          onChange={(e) => setToken(e.target.value)}
          autoComplete="off"
        />
      </div>
      <div className="flex flex-col gap-1">
        <label htmlFor={ids.certificate} className="font-medium">
          {t('form.certificate')}
        </label>
        <Textarea
          id={ids.certificate}
          value={certificate}
          onChange={(e) => setCertificate(e.target.value)}
          rows={3}
          className="font-mono text-xs"
          spellCheck={false}
        />
        <p className="text-xs text-muted-foreground">{t('form.certificateHint')}</p>
      </div>
      {error && (
        <p role="alert" className="text-destructive">
          {error}
        </p>
      )}
      <div className="flex gap-2">
        <Button type="submit" size="sm" disabled={busy || !url.trim() || !token.trim()}>
          {t('form.submit')}
        </Button>
        <Button type="button" variant="ghost" size="sm" onClick={onCancel} disabled={busy}>
          {t('cancel')}
        </Button>
      </div>
    </form>
  )
}
