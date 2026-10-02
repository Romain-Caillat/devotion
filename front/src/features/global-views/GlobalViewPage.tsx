import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Link, useLocation, useParams } from 'react-router'
import { toast } from 'sonner'
import { ListFilter, Plus, X } from 'lucide-react'
import {
  getGlobalViewResults,
  getPage,
  parseSavedQuery,
  setGlobalViewQuery,
  type GlobalCondition,
  type GlobalConditionKind,
  type GlobalConditionOp,
  type GlobalMatch,
  type GlobalQuery,
  type GlobalQueryResult,
} from '@/lib/api'
import { ALL_SEMANTIC_TAGS, blockIcon, effectiveAtLeast, type Block } from '@/lib/types'
import { useDocumentTitle } from '@/lib/documentTitle'
import { semanticTagTexts } from '@/features/database/labels'
import { blockTitle } from '@/lib/utils'
import { useTranslation } from 'react-i18next'
import { i18n } from '@/i18n'
import { formatNumber } from '@/lib/format'
import { layoutErrorMessage } from '@/features/database/layoutErrors'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'
import { useDebouncedEffect } from '@/lib/useDebouncedEffect'
import { flush, queueSave, serializeField } from '@/lib/saveQueue'
import { ShareDialog, useEffectiveRole } from '@/features/permissions'
import { Button } from '@/components/ui/button'
import { formatUtcDate } from '@/features/database/calendarDate'

const TITLE_AUTOSAVE_DELAY = 500
const MAX_CONDITIONS = 16

/** Operators offered per condition kind, in menu order. Their words
 *  live in `globalViews:condition.ops.<kind>.<op>`; number operators
 *  are symbols, the same in every language. */
const OPS: Record<GlobalConditionKind, GlobalConditionOp[]> = {
  date: ['gte', 'lt', 'eq', 'ne', 'gt', 'lte'],
  number: ['gte', 'lte', 'gt', 'lt', 'eq', 'ne'],
  text: ['contains', 'eq', 'ne'],
}

const NUMBER_OP_SYMBOLS: Partial<Record<GlobalConditionOp, string>> = {
  gte: '≥',
  lte: '≤',
  gt: '>',
  lt: '<',
  eq: '=',
  ne: '≠',
}

const KINDS: GlobalConditionKind[] = ['date', 'number', 'text']

function opLabel(kind: GlobalConditionKind, op: GlobalConditionOp): string {
  if (kind === 'number') return NUMBER_OP_SYMBOLS[op] ?? op
  const t = i18n.t as unknown as (key: string) => string
  return t(`globalViews:condition.ops.${kind}.${op}`)
}

interface GlobalViewPageProps {
  /** Keeps the sidebar label in step with a rename. */
  onPageUpdated?: (block: Block) => void
}

/** A condition as the editor holds it: dates as `YYYY-MM-DD`. */
interface DraftCondition {
  kind: GlobalConditionKind
  op: GlobalConditionOp
  value: string
}

function toDraft(q: GlobalQuery): { tags: GlobalQuery['tags']; conditions: DraftCondition[] } {
  return {
    tags: [...q.tags],
    conditions: (q.conditions ?? []).map((c) => ({
      kind: c.kind,
      op: c.op,
      value: c.kind === 'date' ? c.value.slice(0, 10) : c.value,
    })),
  }
}

/** The draft as a query, or null while a condition is incomplete. */
function fromDraft(
  draft: { tags: GlobalQuery['tags']; conditions: DraftCondition[] },
  limit: number | undefined,
): GlobalQuery | null {
  if (draft.tags.length === 0) return null
  const conditions: GlobalCondition[] = []
  for (const c of draft.conditions) {
    const v = c.value.trim()
    if (c.kind === 'date') {
      if (!/^\d{4}-\d{2}-\d{2}$/.test(v)) return null
      conditions.push({ kind: 'date', op: c.op, value: `${v}T00:00:00Z` })
    } else if (c.kind === 'number') {
      if (!/^-?\d+(\.\d+)?$/.test(v)) return null
      conditions.push({ kind: 'number', op: c.op, value: v })
    } else {
      conditions.push({ kind: 'text', op: c.op, value: c.value })
    }
  }
  return { tags: draft.tags, conditions, ...(limit !== undefined ? { limit } : {}) }
}

function formatValue(m: GlobalMatch): string {
  if (m.valueDate) return formatUtcDate(new Date(m.valueDate), 'd MMM yyyy')
  if (m.valueNumber !== undefined) {
    const n = Number(m.valueNumber)
    return Number.isFinite(n) ? formatNumber(n) : m.valueNumber
  }
  return m.valueText ?? ''
}

/**
 * global-query/save-global-views — a saved cross-database question.
 * The question is stored, never the answer: every open asks it again
 * with the reader's own access, and the answer follows live when an
 * entry of any database changes.
 */
export function GlobalViewPage({ onPageUpdated }: GlobalViewPageProps) {
  const { t } = useTranslation(['globalViews', 'common', 'database'])
  const { id } = useParams<{ id: string }>()
  const location = useLocation() as { state?: { focusTitle?: boolean } | null }
  const [block, setBlock] = useState<Block | null>(null)
  const [loadError, setLoadError] = useState<string | null>(null)
  const [result, setResult] = useState<GlobalQueryResult | null>(null)
  const [resultError, setResultError] = useState<string | null>(null)
  const [title, setTitle] = useState('')
  const [draft, setDraft] = useState<{ tags: GlobalQuery['tags']; conditions: DraftCondition[] } | null>(null)
  const [savingQuery, setSavingQuery] = useState(false)
  const [shareOpen, setShareOpen] = useState(false)
  const role = useEffectiveRole(id ?? null)
  const canEdit = effectiveAtLeast(role, 'editor')
  const canShare = effectiveAtLeast(role, 'admin')
  const lastSavedTitle = useRef('')
  const titleRef = useRef<HTMLInputElement>(null)
  const onPageUpdatedRef = useRef(onPageUpdated)
  useEffect(() => {
    onPageUpdatedRef.current = onPageUpdated
  }, [onPageUpdated])

  const saved = useMemo(() => (block ? parseSavedQuery(block.properties) : null), [block])

  /** A server copy of the view: the title input keeps a local edit. */
  const applyServerBlock = useCallback((b: Block) => {
    setBlock(b)
    const serverTitle = blockTitle(b, '')
    setTitle((prev) => (prev === lastSavedTitle.current ? serverTitle : prev))
    lastSavedTitle.current = serverTitle
    onPageUpdatedRef.current?.(b)
  }, [])

  // Load the view; a fast A → B switch drops A's late answer.
  useEffect(() => {
    if (!id) return
    let cancelled = false
    setBlock(null)
    setResult(null)
    setLoadError(null)
    setResultError(null)
    setDraft(null)
    getPage(id)
      .then((b) => {
        if (cancelled) return
        if (b.type !== 'global-view') {
          setLoadError(i18n.t('globalViews:errors.notFound'))
          return
        }
        setBlock(b)
        const loadedTitle = blockTitle(b, '')
        setTitle(loadedTitle)
        lastSavedTitle.current = loadedTitle
      })
      .catch((e) => {
        if (!cancelled) {
          setLoadError(layoutErrorMessage(e, i18n.t('globalViews:errors.load'), 'globalViews'))
        }
      })
    return () => {
      cancelled = true
    }
  }, [id])

  // The editor starts from the saved question, and follows it when it
  // changes elsewhere while nothing is being edited here.
  const savedKey = saved ? JSON.stringify(saved) : ''
  const draftBase = useRef('')
  useEffect(() => {
    if (!saved) return
    setDraft((prev) => {
      const untouched =
        prev === null || JSON.stringify(fromDraft(prev, saved.limit)) === draftBase.current
      draftBase.current = JSON.stringify(fromDraft(toDraft(saved), saved.limit))
      return untouched ? toDraft(saved) : prev
    })
    // `savedKey` stands for `saved`'s content.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [savedKey])

  const loadedId = block?.id
  const resultSeq = useRef(0)
  const refetchResults = useCallback(async () => {
    if (!loadedId) return
    const seq = ++resultSeq.current
    try {
      const r = await getGlobalViewResults(loadedId)
      if (seq !== resultSeq.current) return
      setResult(r)
      setResultError(null)
    } catch (e) {
      if (seq !== resultSeq.current) return
      setResultError(
        layoutErrorMessage(e, i18n.t('globalViews:errors.loadResults'), 'globalViews'),
      )
    }
  }, [loadedId])

  useEffect(() => {
    void refetchResults()
  }, [refetchResults, savedKey])

  // Live: any entry of any database, a database (columns, title,
  // trash), or this view changed elsewhere.
  const pending = useRef<{ results: boolean; view: boolean }>({ results: false, view: false })
  const [liveTick, setLiveTick] = useState(0)
  useBlockChangeSubscription(
    useCallback(
      (event) => {
        if (event.id === loadedId) {
          pending.current.view = true
        } else if (
          event.blockType === 'collection' ||
          (event.blockType === 'page' && event.collectionId)
        ) {
          pending.current.results = true
        } else {
          return
        }
        setLiveTick((t) => t + 1)
      },
      [loadedId],
    ),
  )
  useDebouncedEffect(
    () => {
      const p = pending.current
      pending.current = { results: false, view: false }
      if (p.view && loadedId) {
        getPage(loadedId)
          .then((b) => {
            if (b.id === loadedId) applyServerBlock(b)
          })
          .catch(() => {})
      } else if (p.results) {
        void refetchResults()
      }
    },
    [liveTick],
    200,
  )

  useEffect(() => {
    if (!block) return
    if (location.state?.focusTitle === true && titleRef.current) {
      titleRef.current.focus()
      titleRef.current.select()
    }
  }, [block, location.state])

  // Title autosave through the shared save queue.
  const currentIdRef = useRef(loadedId)
  currentIdRef.current = loadedId
  useEffect(() => {
    if (!loadedId || !canEdit) return
    const current = title
    if (current === lastSavedTitle.current) return
    queueSave(
      {
        blockId: loadedId,
        field: 'title',
        value: current,
        base: serializeField('title', lastSavedTitle.current),
      },
      {
        delay: TITLE_AUTOSAVE_DELAY,
        onSaved: (updated) => {
          if (currentIdRef.current === updated.id) {
            lastSavedTitle.current = current
            setBlock(updated)
          }
          onPageUpdatedRef.current?.(updated)
        },
        onRejected: () => {
          if (currentIdRef.current === loadedId) setTitle(lastSavedTitle.current)
          toast.error(i18n.t('globalViews:errors.rename'), { duration: Infinity })
        },
      },
    )
  }, [loadedId, title, canEdit])
  useEffect(() => {
    if (!loadedId) return
    return () => {
      void flush(loadedId, 'title')
    }
  }, [loadedId])

  const draftQuery = draft ? fromDraft(draft, saved?.limit) : null
  const dirty = draft !== null && JSON.stringify(draftQuery) !== draftBase.current
  const saveQuery = async () => {
    if (!loadedId || !draftQuery || savingQuery) return
    setSavingQuery(true)
    try {
      const updated = await setGlobalViewQuery(loadedId, draftQuery)
      if (currentIdRef.current !== updated.id) return
      draftBase.current = JSON.stringify(draftQuery)
      applyServerBlock(updated)
      toast.success(t('saved'))
    } catch (e) {
      toast.error(layoutErrorMessage(e, t('errors.save'), 'globalViews'))
    } finally {
      setSavingQuery(false)
    }
  }

  const tagTexts = semanticTagTexts()

  const grouped = useMemo(() => {
    if (!result) return []
    const untitled = t('common:untitledDatabase')
    const titles = new Map(result.databases.map((d) => [d.id, d.title || untitled]))
    const groups = new Map<string, GlobalMatch[]>()
    for (const m of result.matches) {
      const list = groups.get(m.databaseId)
      if (list) list.push(m)
      else groups.set(m.databaseId, [m])
    }
    return [...groups.entries()].map(([dbId, matches]) => ({
      id: dbId,
      title: titles.get(dbId) ?? untitled,
      matches,
    }))
  }, [result, t])

  // The tab names the view as its title field shows it.
  const shownView = loadError || !draft ? null : block
  useDocumentTitle(shownView ? title || t('titlePlaceholder') : null, {
    icon: shownView ? blockIcon(shownView) : null,
  })

  if (loadError) {
    return (
      <div className="flex flex-1 items-center justify-center text-sm text-muted-foreground">
        {loadError}
      </div>
    )
  }
  if (!block || !draft) {
    return (
      <div className="flex flex-1 items-center justify-center text-sm text-muted-foreground">
        {t('common:status.loading')}
      </div>
    )
  }

  const updateCondition = (i: number, patch: Partial<DraftCondition>) =>
    setDraft((d) =>
      d
        ? { ...d, conditions: d.conditions.map((c, j) => (j === i ? { ...c, ...patch } : c)) }
        : d,
    )

  return (
    <div className="flex flex-1 flex-col overflow-auto px-4 py-6 md:px-12 md:py-8">
      <div className="mx-auto flex w-full max-w-4xl flex-col gap-6">
        <div className="flex items-center gap-2">
          <ListFilter className="h-5 w-5 shrink-0 text-muted-foreground" aria-hidden />
          <input
            ref={titleRef}
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            readOnly={!canEdit}
            placeholder={t('titlePlaceholder')}
            aria-label={t('titleLabel')}
            className="min-w-0 flex-1 bg-transparent text-2xl font-semibold text-foreground outline-none placeholder:text-muted-foreground"
          />
          {canShare && (
            <Button variant="ghost" size="sm" onClick={() => setShareOpen(true)}>
              {t('share')}
            </Button>
          )}
        </div>
        {/* What a view is, in one line: a first-time reader (the owner
         *  included) otherwise mistakes the tag chips for table columns. */}
        <p className="-mt-4 text-sm text-muted-foreground">{t('intro')}</p>

        <section aria-label={t('question')} className="flex flex-col gap-3 rounded-lg border border-border p-4">
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-sm text-muted-foreground">{t('showTagged')}</span>
            {ALL_SEMANTIC_TAGS.map((tag) => {
              const on = draft.tags.includes(tag)
              return (
                <button
                  key={tag}
                  type="button"
                  aria-pressed={on}
                  disabled={!canEdit}
                  title={tagTexts.descriptions[tag]}
                  onClick={() =>
                    setDraft((d) =>
                      d
                        ? { ...d, tags: on ? d.tags.filter((x) => x !== tag) : [...d.tags, tag] }
                        : d,
                    )
                  }
                  className={`rounded-full border px-2.5 py-0.5 text-xs pointer-coarse:min-h-11 ${
                    on
                      ? 'border-primary bg-primary text-primary-foreground'
                      : 'border-border text-foreground hover:bg-muted'
                  } disabled:opacity-60`}
                >
                  {tagTexts.labels[tag]}
                </button>
              )
            })}
          </div>
          {draft.conditions.map((c, i) => (
            <div key={i} className="flex flex-wrap items-center gap-2" data-testid="view-condition">
              <select
                aria-label={t('condition.kindLabel')}
                value={c.kind}
                disabled={!canEdit}
                onChange={(e) => {
                  const kind = e.target.value as GlobalConditionKind
                  updateCondition(i, { kind, op: OPS[kind][0], value: '' })
                }}
                className="rounded border border-border bg-background px-2 py-1 text-sm"
              >
                {KINDS.map((k) => (
                  <option key={k} value={k}>
                    {t(`condition.kinds.${k}`)}
                  </option>
                ))}
              </select>
              <select
                aria-label={t('condition.opLabel')}
                value={c.op}
                disabled={!canEdit}
                onChange={(e) => updateCondition(i, { op: e.target.value as GlobalConditionOp })}
                className="rounded border border-border bg-background px-2 py-1 text-sm"
              >
                {OPS[c.kind].map((op) => (
                  <option key={op} value={op}>
                    {opLabel(c.kind, op)}
                  </option>
                ))}
              </select>
              <input
                aria-label={t('condition.valueLabel')}
                type={c.kind === 'date' ? 'date' : 'text'}
                inputMode={c.kind === 'number' ? 'decimal' : undefined}
                value={c.value}
                readOnly={!canEdit}
                onChange={(e) => updateCondition(i, { value: e.target.value })}
                className="min-w-0 flex-1 rounded border border-border bg-background px-2 py-1 text-sm"
              />
              {canEdit && (
                <button
                  type="button"
                  aria-label={t('condition.remove')}
                  onClick={() =>
                    setDraft((d) =>
                      d ? { ...d, conditions: d.conditions.filter((_, j) => j !== i) } : d,
                    )
                  }
                  className="rounded p-1 text-muted-foreground hover:bg-muted hover:text-foreground pointer-coarse:min-h-11 pointer-coarse:min-w-11"
                >
                  <X className="h-4 w-4" aria-hidden />
                </button>
              )}
            </div>
          ))}
          {canEdit && (
            <div className="flex flex-wrap items-center justify-between gap-2">
              <button
                type="button"
                disabled={draft.conditions.length >= MAX_CONDITIONS}
                onClick={() =>
                  setDraft((d) =>
                    d
                      ? { ...d, conditions: [...d.conditions, { kind: 'date', op: 'gte', value: '' }] }
                      : d,
                  )
                }
                className="flex items-center gap-1 rounded px-2 py-1 text-sm text-muted-foreground hover:bg-muted hover:text-foreground disabled:opacity-50 pointer-coarse:min-h-11"
              >
                <Plus className="h-4 w-4" aria-hidden />
                {t('condition.add')}
              </button>
              <Button size="sm" onClick={saveQuery} disabled={!dirty || !draftQuery || savingQuery}>
                {t('save')}
              </Button>
            </div>
          )}
          {canEdit && dirty && !draftQuery && (
            <p className="text-xs text-muted-foreground">
              {t('incomplete')}
            </p>
          )}
        </section>

        <section aria-label={t('results.label')} className="flex flex-col gap-4">
          {resultError ? (
            <p className="text-sm text-destructive">{resultError}</p>
          ) : result === null ? (
            <p className="text-sm text-muted-foreground">{t('results.loading')}</p>
          ) : grouped.length === 0 ? (
            <div className="flex flex-col gap-1 text-sm text-muted-foreground">
              <p>{t('results.none')}</p>
              <p className="text-xs">{t('results.noneHint')}</p>
            </div>
          ) : (
            grouped.map((g) => (
              <div key={g.id} className="flex flex-col gap-1">
                <h2 className="text-sm font-semibold text-muted-foreground">{g.title}</h2>
                <ul className="divide-y divide-border rounded-lg border border-border">
                  {g.matches.map((m) => (
                    <li key={`${m.entryId}:${m.property}`} className="flex items-center gap-3 px-3 py-2 text-sm">
                      <Link
                        to={`/page/${m.entryId}`}
                        className="min-w-0 flex-1 truncate text-foreground hover:underline"
                      >
                        {m.entryTitle || t('common:untitled')}
                      </Link>
                      <span className="shrink-0 text-xs text-muted-foreground">{m.property}</span>
                      <span className="shrink-0 tabular-nums text-foreground">{formatValue(m)}</span>
                    </li>
                  ))}
                </ul>
              </div>
            ))
          )}
          {result?.truncated && (
            <p className="text-xs text-muted-foreground">
              {t('results.truncated')}
            </p>
          )}
        </section>
      </div>
      {id && (
        <ShareDialog
          open={shareOpen}
          onOpenChange={setShareOpen}
          objectId={id}
          objectKindLabel="view"
        />
      )}
    </div>
  )
}
