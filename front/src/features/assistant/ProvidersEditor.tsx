import { useId, useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { X } from 'lucide-react'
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
import { apiErrorMessage, codeText } from '@/lib/errorMessages'
import {
  createProvider,
  deleteProvider,
  testProvider,
  updateProvider,
  type Capability,
  type ModelPrice,
  type Provider,
  type ProviderInput,
  type ProviderKind,
} from '@/lib/llm'
import { SettingsItemRow } from '@/features/settings/SettingsItemRow'

type Screen = { kind: 'list' } | { kind: 'add' } | { kind: 'edit'; provider: Provider }

/**
 * intelligence/configure-models — the owner's providers: add, edit,
 * test, delete. The key field is write-only: an existing key shows as
 * "•••• ends with 4f2a" and stays unless replaced or removed.
 */
export function ProvidersEditor({ providers, onChanged }: { providers: Provider[]; onChanged: () => void }) {
  const { t } = useTranslation('assistant')
  const [screen, setScreen] = useState<Screen>({ kind: 'list' })
  const [testing, setTesting] = useState<string | null>(null)
  const [pendingDelete, setPendingDelete] = useState<Provider | null>(null)
  const [deleting, setDeleting] = useState(false)

  const runTest = async (p: Provider) => {
    setTesting(p.id)
    try {
      const outcome = await testProvider(p.id)
      if (outcome.ok) toast.success(t('providers.testOk', { name: p.name }))
      else {
        const reason = codeText(outcome.code) ?? t('try.failed')
        toast.error(t('providers.testFailed', { name: p.name, reason }))
      }
    } catch (e) {
      toast.error(apiErrorMessage(e, 'assistant') ?? t('try.failed'))
    } finally {
      setTesting(null)
    }
  }

  const confirmDelete = async () => {
    if (!pendingDelete) return
    setDeleting(true)
    try {
      await deleteProvider(pendingDelete.id)
      toast.success(t('providers.deleted', { name: pendingDelete.name }))
      setPendingDelete(null)
      onChanged()
    } catch (e) {
      toast.error(apiErrorMessage(e, 'assistant') ?? t('providers.deleteFailed'))
    } finally {
      setDeleting(false)
    }
  }

  const unpriced = (p: Provider) => p.models.filter((m) => m.needsPrice).length

  const keyText = (p: Provider) =>
    p.apiKeyLast4
      ? t('providers.keyHint', { last4: p.apiKeyLast4 })
      : p.hasApiKey
        ? t('providers.keySaved')
        : t('providers.noKey')

  return (
    <div className="flex flex-col gap-3">
      <div>
        <h4 className="font-medium">{t('providers.title')}</h4>
        <p className="text-sm text-muted-foreground">{t('providers.intro')}</p>
      </div>
      {providers.length === 0 ? (
        <p className="text-sm">{t('providers.empty')}</p>
      ) : (
        <ul className="flex flex-col gap-2" aria-label={t('providers.title')}>
          {providers.map((p) => (
            <li key={p.id}>
              <SettingsItemRow
                name={p.name}
                detail={[
                  t('providers.detail', {
                    kind: t(`kindsShort.${p.kind}`),
                    count: p.models.length,
                    key: keyText(p),
                  }),
                  ...(unpriced(p) > 0 ? [t('providers.unpriced', { count: unpriced(p) })] : []),
                ].join(' · ')}
                busy={testing === p.id}
                primary={
                  <>
                    <Button variant="outline" size="sm" onClick={() => void runTest(p)} disabled={testing === p.id}>
                      {t('providers.test')}
                    </Button>
                    <Button variant="ghost" size="sm" onClick={() => setScreen({ kind: 'edit', provider: p })}>
                      {t('providers.edit')}
                    </Button>
                  </>
                }
                menuItems={
                  <>
                    <ItemMenuItem onClick={() => void runTest(p)}>{t('providers.test')}</ItemMenuItem>
                    <ItemMenuItem onClick={() => setScreen({ kind: 'edit', provider: p })}>
                      {t('providers.edit')}
                    </ItemMenuItem>
                    <ItemMenuItem onClick={() => setPendingDelete(p)}>{t('providers.delete')}</ItemMenuItem>
                  </>
                }
              />
            </li>
          ))}
        </ul>
      )}

      {screen.kind === 'list' ? (
        <div>
          <Button size="sm" onClick={() => setScreen({ kind: 'add' })}>
            {t('providers.add')}
          </Button>
        </div>
      ) : (
        <ProviderForm
          key={screen.kind === 'edit' ? screen.provider.id : 'new'}
          provider={screen.kind === 'edit' ? screen.provider : null}
          onCancel={() => setScreen({ kind: 'list' })}
          onSaved={() => {
            setScreen({ kind: 'list' })
            onChanged()
          }}
        />
      )}

      <AlertDialog open={pendingDelete !== null} onOpenChange={(open) => !open && !deleting && setPendingDelete(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{pendingDelete && t('providers.deleteTitle', { name: pendingDelete.name })}</AlertDialogTitle>
            <AlertDialogDescription>{t('providers.deleteDescription')}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={deleting}>{t('form.cancel')}</AlertDialogCancel>
            <AlertDialogAction onClick={() => void confirmDelete()} disabled={deleting}>
              {t('providers.deleteConfirm')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}

interface ModelDraft {
  key: number
  id: string
  label: string
  text: boolean
  vision: boolean
  egress: string
  /** Euros per million tokens, as typed ("0,25"); all empty: no price. */
  priceIn: string
  priceOut: string
  /** Optional cache prices; empty: the server's default. */
  priceCacheRead: string
  priceCacheWrite: string
}

const priceText = (n: number | undefined) => (n === undefined ? '' : String(n))

/** A typed price ("0,25" or "0.25"); `null` when it is not a number. */
function parsePrice(text: string): number | null {
  const t = text.trim().replace(',', '.')
  if (!/^\d+(\.\d+)?$/.test(t)) return null
  return Number(t)
}

let nextDraftKey = 0

function draftsOf(p: Provider | null): ModelDraft[] {
  return (p?.models ?? []).map((m) => ({
    key: nextDraftKey++,
    id: m.id,
    label: m.label === m.id ? '' : m.label,
    text: m.capabilities.includes('text'),
    vision: m.capabilities.includes('vision'),
    egress: m.egressOverride ?? '',
    priceIn: priceText(m.price?.input),
    priceOut: priceText(m.price?.output),
    priceCacheRead: priceText(m.price?.cacheRead),
    priceCacheWrite: priceText(m.price?.cacheWrite),
  }))
}

function ProviderForm({
  provider,
  onCancel,
  onSaved,
}: {
  provider: Provider | null
  onCancel: () => void
  onSaved: () => void
}) {
  const { t } = useTranslation('assistant')
  const [name, setName] = useState(provider?.name ?? '')
  const [kind, setKind] = useState<ProviderKind>(provider?.kind ?? 'openai_compatible')
  const [baseUrl, setBaseUrl] = useState(provider?.baseUrl ?? '')
  const [apiKey, setApiKey] = useState('')
  const [removeKey, setRemoveKey] = useState(false)
  const [models, setModels] = useState<ModelDraft[]>(() => draftsOf(provider))
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const ids = { name: useId(), kind: useId(), url: useId(), key: useId() }

  const derived = provider?.derivedEgress === 'local' ? t('form.egressLocal') : (provider?.derivedEgress ?? name)

  const patchModel = (key: number, change: Partial<ModelDraft>) =>
    setModels((list) => list.map((m) => (m.key === key ? { ...m, ...change } : m)))

  const submit = async (e: FormEvent) => {
    e.preventDefault()
    const named = models.filter((m) => m.id.trim())
    const prices = new Map<number, ModelPrice>()
    for (const m of named) {
      const typed = [m.priceIn, m.priceOut, m.priceCacheRead, m.priceCacheWrite]
      if (typed.every((p) => !p.trim())) continue
      const input = m.priceIn.trim() ? parsePrice(m.priceIn) : 0
      const output = m.priceOut.trim() ? parsePrice(m.priceOut) : 0
      const cacheRead = m.priceCacheRead.trim() ? parsePrice(m.priceCacheRead) : undefined
      const cacheWrite = m.priceCacheWrite.trim() ? parsePrice(m.priceCacheWrite) : undefined
      if (input === null || output === null || cacheRead === null || cacheWrite === null) {
        setError(t('form.priceInvalid', { name: m.id.trim() }))
        return
      }
      prices.set(m.key, {
        input,
        output,
        ...(cacheRead !== undefined ? { cacheRead } : {}),
        ...(cacheWrite !== undefined ? { cacheWrite } : {}),
      })
    }
    setBusy(true)
    setError(null)
    const input: ProviderInput = {
      name: name.trim(),
      kind,
      baseUrl: baseUrl.trim(),
      models: named.map((m) => {
        const price = prices.get(m.key)
        return {
          id: m.id.trim(),
          ...(m.label.trim() ? { label: m.label.trim() } : {}),
          capabilities: [...(m.text ? ['text'] : []), ...(m.vision ? ['vision'] : [])] as Capability[],
          ...(m.egress.trim() ? { egress: m.egress.trim() } : {}),
          ...(price ? { price } : {}),
        }
      }),
    }
    if (apiKey.trim()) input.apiKey = apiKey.trim()
    else if (provider && removeKey) input.apiKey = null
    try {
      const saved = provider ? await updateProvider(provider.id, input) : await createProvider(input)
      toast.success(t('form.saved', { name: saved.name }))
      onSaved()
    } catch (err) {
      setError(apiErrorMessage(err, 'assistant') ?? t('form.saveFailed'))
    } finally {
      setBusy(false)
    }
  }

  const keyPlaceholder = !provider?.hasApiKey
    ? t('form.apiKeyNew')
    : provider.apiKeyLast4
      ? t('form.apiKeyKeep', { last4: provider.apiKeyLast4 })
      : t('form.apiKeyKeepNoHint')

  return (
    <form
      className="flex flex-col gap-3 rounded-md border border-border p-3 text-sm"
      onSubmit={submit}
      noValidate
      aria-label={provider ? t('form.editTitle', { name: provider.name }) : t('form.addTitle')}
    >
      <p className="font-medium">{provider ? t('form.editTitle', { name: provider.name }) : t('form.addTitle')}</p>
      <div className="flex flex-col gap-1">
        <label htmlFor={ids.name} className="font-medium">
          {t('form.name')}
        </label>
        <Input id={ids.name} value={name} onChange={(e) => setName(e.target.value)} placeholder={t('form.namePlaceholder')} maxLength={80} />
      </div>
      <div className="flex flex-col gap-1">
        <label htmlFor={ids.kind} className="font-medium">
          {t('form.kind')}
        </label>
        <select
          id={ids.kind}
          value={kind}
          onChange={(e) => setKind(e.target.value as ProviderKind)}
          className="rounded border border-input bg-background px-2 py-1 focus:outline-none focus:ring-1 focus:ring-ring"
        >
          <option value="openai_compatible">{t('kinds.openai_compatible')}</option>
          <option value="anthropic">{t('kinds.anthropic')}</option>
        </select>
      </div>
      <div className="flex flex-col gap-1">
        <label htmlFor={ids.url} className="font-medium">
          {t('form.baseUrl')}
        </label>
        <Input id={ids.url} value={baseUrl} onChange={(e) => setBaseUrl(e.target.value)} inputMode="url" autoComplete="off" />
        <p className="text-xs text-muted-foreground">
          {kind === 'anthropic' ? t('form.baseUrlHintAnthropic') : t('form.baseUrlHintOpenai')}
        </p>
      </div>
      <div className="flex flex-col gap-1">
        <label htmlFor={ids.key} className="font-medium">
          {t('form.apiKey')}
        </label>
        <Input
          id={ids.key}
          type="password"
          value={apiKey}
          onChange={(e) => {
            setApiKey(e.target.value)
            setRemoveKey(false)
          }}
          placeholder={keyPlaceholder}
          autoComplete="new-password"
          disabled={removeKey}
        />
        {provider?.hasApiKey && (
          <div>
            {removeKey ? (
              <p className="text-xs text-muted-foreground">{t('form.keyWillBeRemoved')}</p>
            ) : (
              <Button type="button" variant="ghost" size="sm" onClick={() => { setRemoveKey(true); setApiKey('') }}>
                {t('form.removeKey')}
              </Button>
            )}
          </div>
        )}
      </div>

      <fieldset className="flex flex-col gap-2">
        <legend className="font-medium">{t('form.models')}</legend>
        {models.map((m) => (
          <ModelRow key={m.key} model={m} derived={derived} onChange={(c) => patchModel(m.key, c)} onRemove={() => setModels((l) => l.filter((x) => x.key !== m.key))} />
        ))}
        <div>
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() =>
              setModels((l) => [
                ...l,
                { key: nextDraftKey++, id: '', label: '', text: true, vision: false, egress: '', priceIn: '', priceOut: '', priceCacheRead: '', priceCacheWrite: '' },
              ])
            }
          >
            {t('form.addModel')}
          </Button>
        </div>
      </fieldset>

      {error && (
        <p role="alert" className="text-destructive">
          {error}
        </p>
      )}
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" size="sm" onClick={onCancel} disabled={busy}>
          {t('form.cancel')}
        </Button>
        <Button type="submit" size="sm" disabled={busy}>
          {t('form.save')}
        </Button>
      </div>
    </form>
  )
}

function ModelRow({
  model,
  derived,
  onChange,
  onRemove,
}: {
  model: ModelDraft
  derived: string
  onChange: (change: Partial<ModelDraft>) => void
  onRemove: () => void
}) {
  const { t } = useTranslation('assistant')
  return (
    <div className="flex flex-col gap-2 rounded-md border border-border p-2">
      <div className="flex flex-wrap items-center gap-2">
        <Input
          aria-label={t('form.modelId')}
          placeholder={t('form.modelId')}
          value={model.id}
          onChange={(e) => onChange({ id: e.target.value })}
          className="min-w-40 flex-1"
          maxLength={200}
        />
        <Input
          aria-label={t('form.modelLabel')}
          placeholder={t('form.modelLabel')}
          value={model.label}
          onChange={(e) => onChange({ label: e.target.value })}
          className="min-w-40 flex-1"
          maxLength={120}
        />
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          aria-label={t('form.removeModel', { name: model.id || model.label })}
          onClick={onRemove}
        >
          <X size={14} aria-hidden />
        </Button>
      </div>
      <div className="flex flex-wrap items-center gap-4">
        <label className="flex items-center gap-1">
          <input type="checkbox" className="size-4 accent-primary" checked={model.text} onChange={(e) => onChange({ text: e.target.checked })} />
          {t('form.text')}
        </label>
        <label className="flex items-center gap-1">
          <input type="checkbox" className="size-4 accent-primary" checked={model.vision} onChange={(e) => onChange({ vision: e.target.checked })} />
          {t('form.vision')}
        </label>
        <label className="flex flex-1 items-center gap-2">
          <span className="shrink-0">{t('form.egress')}</span>
          <Input value={model.egress} onChange={(e) => onChange({ egress: e.target.value })} placeholder={derived} maxLength={80} />
        </label>
      </div>
      <p className="text-xs text-muted-foreground">{t('form.egressHint', { derived })}</p>
      <div className="flex flex-wrap items-center gap-4">
        <label className="flex items-center gap-2">
          <span className="shrink-0">{t('form.priceInput')}</span>
          <Input
            value={model.priceIn}
            onChange={(e) => onChange({ priceIn: e.target.value })}
            inputMode="decimal"
            className="w-24"
            placeholder="0"
          />
        </label>
        <label className="flex items-center gap-2">
          <span className="shrink-0">{t('form.priceOutput')}</span>
          <Input
            value={model.priceOut}
            onChange={(e) => onChange({ priceOut: e.target.value })}
            inputMode="decimal"
            className="w-24"
            placeholder="0"
          />
        </label>
        <label className="flex items-center gap-2">
          <span className="shrink-0">{t('form.priceCacheRead')}</span>
          <Input
            value={model.priceCacheRead}
            onChange={(e) => onChange({ priceCacheRead: e.target.value })}
            inputMode="decimal"
            className="w-24"
          />
        </label>
        <label className="flex items-center gap-2">
          <span className="shrink-0">{t('form.priceCacheWrite')}</span>
          <Input
            value={model.priceCacheWrite}
            onChange={(e) => onChange({ priceCacheWrite: e.target.value })}
            inputMode="decimal"
            className="w-24"
          />
        </label>
      </div>
      <p className="text-xs text-muted-foreground">{t('form.priceHint')}</p>
      <p className="text-xs text-muted-foreground">{t('form.priceCacheHint')}</p>
    </div>
  )
}
