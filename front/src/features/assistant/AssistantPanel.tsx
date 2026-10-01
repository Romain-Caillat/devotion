import { useCallback, useEffect, useId, useRef, useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { ApiError } from '@/lib/api'
import { apiErrorMessage, codeText } from '@/lib/errorMessages'
import {
  getMyModels,
  listAvailableModels,
  listProviders,
  sameModel,
  setMyModels,
  tryModel,
  type AvailableModel,
  type ModelRef,
  type MyModels,
  type Provider,
  type Purpose,
} from '@/lib/llm'
import { ProvidersEditor } from './ProvidersEditor'
import { SpendingSection } from './SpendingSection'
import { useEgressText } from './useEgressText'

const FIELD: Record<Purpose, keyof MyModels> = { questions: 'questionsModel', documents: 'documentsModel' }

/**
 * intelligence/configure-models — Settings › Assistant. Every person
 * chooses their model for questions and for documents (or none), each
 * option saying where it sends excerpts, and can try it. The owner also
 * manages the providers; the server is the judge (the providers list is
 * a 404 for anyone else).
 */
export function AssistantPanel() {
  const { t } = useTranslation(['assistant', 'common'])
  const [models, setModels] = useState<AvailableModel[] | null>(null)
  const [mine, setMine] = useState<MyModels | null>(null)
  const [loadError, setLoadError] = useState(false)
  const [providers, setProviders] = useState<Provider[] | null>(null)

  const load = useCallback(() => {
    Promise.all([listAvailableModels(), getMyModels()])
      .then(([available, me]) => {
        setModels(available)
        setMine(me)
        setLoadError(false)
      })
      .catch(() => setLoadError(true))
  }, [])

  const loadProviders = useCallback(() => {
    listProviders()
      .then(setProviders)
      .catch((e) => {
        if (e instanceof ApiError && e.status === 404) setProviders(null)
      })
  }, [])

  useEffect(() => {
    load()
    loadProviders()
  }, [load, loadProviders])

  const choose = async (purpose: Purpose, ref: ModelRef | null) => {
    if (!mine) return
    const field = FIELD[purpose]
    const before = mine
    setMine({ ...mine, [field]: ref })
    try {
      setMine(await setMyModels({ [field]: ref }))
    } catch (e) {
      setMine(before)
      toast.error(apiErrorMessage(e, 'assistant') ?? t('choice.saveFailed'))
    }
  }

  if (loadError && !models) {
    return (
      <div className="flex flex-col items-start gap-2">
        <p role="alert" className="text-destructive">
          {t('panel.loadFailed')}
        </p>
        <Button variant="outline" size="sm" onClick={load}>
          {t('panel.retry')}
        </Button>
      </div>
    )
  }
  if (!models || !mine) return <p className="text-muted-foreground">{t('common:status.loading')}</p>

  const isOwner = providers !== null
  const tryPurpose: Purpose | null = mine.questionsModel ? 'questions' : mine.documentsModel ? 'documents' : null

  return (
    <div className="flex flex-col gap-6">
      <p className="text-sm text-muted-foreground">{t('panel.intro')}</p>

      {models.length === 0 ? (
        <p className="text-sm">{isOwner ? t('choice.noModelsOwner') : t('choice.noModels')}</p>
      ) : (
        <div className="flex flex-col gap-4">
          {(['questions', 'documents'] as const).map((purpose) => (
            <ModelSelect
              key={purpose}
              purpose={purpose}
              models={models}
              value={mine[FIELD[purpose]]}
              onChange={(ref) => void choose(purpose, ref)}
            />
          ))}
        </div>
      )}

      {tryPurpose && <TryModel purpose={tryPurpose} />}

      <SpendingSection key={isOwner ? 'owner' : 'member'} isOwner={isOwner} />

      {isOwner && (
        <ProvidersEditor
          providers={providers}
          onChanged={() => {
            load()
            loadProviders()
          }}
        />
      )}
    </div>
  )
}

function refKey(ref: { providerId: string; modelId: string }): string {
  return JSON.stringify([ref.providerId, ref.modelId])
}

function ModelSelect({
  purpose,
  models,
  value,
  onChange,
}: {
  purpose: Purpose
  models: AvailableModel[]
  value: ModelRef | null
  onChange: (ref: ModelRef | null) => void
}) {
  const { t } = useTranslation('assistant')
  const egressText = useEgressText()
  const id = useId()
  const hintId = useId()
  const selected = models.find((m) => sameModel(m, value)) ?? null
  const noVision = purpose === 'documents' && selected && !selected.capabilities.includes('vision')
  return (
    <div className="flex flex-col gap-1 text-sm">
      <label htmlFor={id} className="font-medium">
        {purpose === 'questions' ? t('choice.questions') : t('choice.documents')}
      </label>
      <select
        id={id}
        aria-describedby={selected ? hintId : undefined}
        value={selected ? refKey(selected) : ''}
        onChange={(e) => {
          const next = models.find((m) => refKey(m) === e.target.value)
          onChange(next ? { providerId: next.providerId, modelId: next.modelId } : null)
        }}
        className="max-w-md rounded border border-input bg-background px-2 py-1 focus:outline-none focus:ring-1 focus:ring-ring"
      >
        <option value="">{t('choice.none')}</option>
        {models.map((m) => (
          <option key={refKey(m)} value={refKey(m)}>
            {t('choice.option', { label: m.label, egress: egressText(m.egress) })}
          </option>
        ))}
      </select>
      {selected && (
        <p id={hintId} className="text-xs text-muted-foreground">
          {egressText(selected.egress)}
          {noVision && <span className="block">{t('choice.noVision')}</span>}
        </p>
      )}
    </div>
  )
}

/** A test question to the person's model, answered as it streams. */
function TryModel({ purpose }: { purpose: Purpose }) {
  const { t } = useTranslation('assistant')
  const egressText = useEgressText()
  const [prompt, setPrompt] = useState('')
  const [answer, setAnswer] = useState('')
  const [mention, setMention] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [running, setRunning] = useState(false)
  const abortRef = useRef<AbortController | null>(null)
  const inputId = useId()

  useEffect(() => () => abortRef.current?.abort(), [])

  const send = async (e: FormEvent) => {
    e.preventDefault()
    const question = prompt.trim()
    if (!question || running) return
    const controller = new AbortController()
    abortRef.current = controller
    setRunning(true)
    setAnswer('')
    setError(null)
    setMention(null)
    try {
      for await (const ev of tryModel(purpose, question, controller.signal)) {
        if (ev.type === 'model') setMention(t('choice.option', { label: ev.model.label, egress: egressText(ev.model.egress) }))
        else if (ev.type === 'token') setAnswer((a) => a + ev.text)
        else if (ev.type === 'error') setError(codeText(ev.code) ?? t('try.failed'))
      }
    } catch (err) {
      if (!(err instanceof DOMException && err.name === 'AbortError')) {
        setError(apiErrorMessage(err, 'assistant') ?? t('try.failed'))
      }
    } finally {
      setRunning(false)
      abortRef.current = null
    }
  }

  return (
    <form className="flex flex-col gap-2 text-sm" onSubmit={send}>
      <label htmlFor={inputId} className="font-medium">
        {t('try.label')}
      </label>
      <div className="flex gap-2">
        <Input
          id={inputId}
          value={prompt}
          onChange={(e) => setPrompt(e.target.value)}
          placeholder={t('try.placeholder')}
          maxLength={2000}
        />
        {running ? (
          <Button type="button" variant="outline" size="sm" onClick={() => abortRef.current?.abort()}>
            {t('try.stop')}
          </Button>
        ) : (
          <Button type="submit" size="sm" disabled={!prompt.trim()}>
            {t('try.send')}
          </Button>
        )}
      </div>
      <p className="text-xs text-muted-foreground">{t('try.hint')}</p>
      {mention && <p className="text-xs text-muted-foreground">{mention}</p>}
      {(answer || running) && (
        <output aria-label={t('try.answer')} aria-live="polite" className="whitespace-pre-wrap rounded-md bg-muted p-2">
          {answer}
        </output>
      )}
      {error && (
        <p role="alert" className="text-destructive">
          {error}
        </p>
      )}
    </form>
  )
}
