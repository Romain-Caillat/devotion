import { useEffect, useId, useMemo, useState } from 'react'
import type { TElement } from 'platejs'
import { ArrowDown, ArrowUp, Plus, Trash2 } from 'lucide-react'
import { useTranslation } from 'react-i18next'

import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { getBlockGql, listPageTree } from '@/lib/api'
import type { Block, Property } from '@/lib/types'
import { blockTitle } from '@/lib/utils'

import {
  ACTION_PROGRAM_VERSION,
  STEP_TYPES,
  TARGETS_OF,
  cellText,
  cellValue,
  isKnownStep,
  moveStep,
  newStep,
  stepProblem,
  type ActionProgram,
  type ActionStep,
  type KnownStep,
  type StepType,
  type Target,
  type TargetKind,
} from './model'

export interface ActionStepsDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  label: string
  program: ActionProgram
  /** The page or entry holding the button. */
  hostId: string | null
  /** The block right below the button, to use as content (or null). */
  captureBelow: () => TElement | null
  onSave: (label: string, program: ActionProgram) => void
}

/** What the pickers choose from, loaded once per opening. */
interface Choices {
  pages: Block[]
  databases: Block[]
  /** The database the host entry belongs to, when it is one. */
  hostDatabase: Block | null
}

const FIELD =
  'w-full rounded-md border border-input bg-background px-2 py-1 text-sm focus:outline-none focus:ring-1 focus:ring-ring'

function schemaOf(database: Block | null | undefined): Property[] {
  const schema = database?.properties.schema
  return Array.isArray(schema) ? (schema as Property[]) : []
}

/** Columns a step may write: not the title, not computed ones. */
function writable(schema: Property[]): Property[] {
  return schema.filter((p) => !['formula', 'rollup', 'relation', 'file', 'api-embed'].includes(p.type) && p.name.toLowerCase() !== 'title')
}

/**
 * editor/run-action-buttons — the step editor, like a shortcut in
 * Apple's Shortcuts: a list of step cards run top to bottom, each with
 * its own settings, added, removed and moved one place at a time.
 */
export function ActionStepsDialog({
  open,
  onOpenChange,
  label,
  program,
  hostId,
  captureBelow,
  onSave,
}: ActionStepsDialogProps) {
  const { t } = useTranslation(['editor', 'common'])
  const [draftLabel, setDraftLabel] = useState(label)
  const [steps, setSteps] = useState<ActionStep[]>(program.steps)
  const [choices, setChoices] = useState<Choices | null>(null)
  const [loadFailed, setLoadFailed] = useState(false)
  const [adding, setAdding] = useState<StepType>('insertTemplate')
  const labelId = useId()

  // A fresh draft at each opening only: the button re-renders (and
  // re-reads its program) while the dialog is open.
  useEffect(() => {
    if (!open) return
    setDraftLabel(label)
    setSteps(program.steps)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open])

  useEffect(() => {
    if (!open) return
    let cancelled = false
    Promise.all([listPageTree(), hostId ? getBlockGql(hostId).catch(() => null) : Promise.resolve(null)])
      .then(([rows, host]) => {
        if (cancelled) return
        const alive = rows.filter((b) => b.alive)
        const databases = alive.filter((b) => b.type === 'collection')
        setChoices({
          pages: alive.filter((b) => b.type === 'page'),
          databases,
          hostDatabase: databases.find((d) => d.id === host?.parentId) ?? null,
        })
        setLoadFailed(false)
      })
      .catch(() => {
        if (!cancelled) setLoadFailed(true)
      })
    return () => {
      cancelled = true
    }
  }, [open, hostId])

  const problems = steps.map((s, i) => stepProblem(s, i))
  const canSave = problems.every((p) => p === null)

  const update = (index: number, step: ActionStep) =>
    setSteps((all) => all.map((s, i) => (i === index ? step : s)))

  const save = () => {
    onSave(draftLabel.trim(), { version: ACTION_PROGRAM_VERSION, steps })
    onOpenChange(false)
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-h-[90vh] overflow-y-auto sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{t('actionButton.dialog.title')}</DialogTitle>
          <DialogDescription>{t('actionButton.dialog.description')}</DialogDescription>
        </DialogHeader>

        <div className="flex flex-col gap-1">
          <label htmlFor={labelId} className="text-xs font-medium">
            {t('actionButton.dialog.label')}
          </label>
          <input
            id={labelId}
            className={FIELD}
            value={draftLabel}
            placeholder={t('actionButton.defaultLabel')}
            onChange={(e) => setDraftLabel(e.target.value)}
          />
        </div>

        {loadFailed && (
          <p role="alert" className="text-xs text-destructive">
            {t('actionButton.dialog.loadFailed')}
          </p>
        )}

        <ol className="flex flex-col gap-2" aria-label={t('actionButton.dialog.steps')}>
          {steps.length === 0 && <li className="text-sm text-muted-foreground">{t('actionButton.dialog.empty')}</li>}
          {steps.map((step, index) => (
            <StepCard
              key={step.id}
              step={step}
              index={index}
              count={steps.length}
              choices={choices}
              previous={index > 0 ? steps[index - 1] : null}
              problem={problems[index]}
              captureBelow={captureBelow}
              onChange={(next) => update(index, next)}
              onMove={(to) => setSteps((all) => moveStep(all, index, to))}
              onRemove={() => setSteps((all) => all.filter((_, i) => i !== index))}
            />
          ))}
        </ol>

        <div className="flex items-center gap-2">
          <select
            className={FIELD}
            aria-label={t('actionButton.dialog.newStepType')}
            value={adding}
            onChange={(e) => setAdding(e.target.value as StepType)}
          >
            {STEP_TYPES.map((type) => (
              <option key={type} value={type}>
                {t(`actionButton.types.${type}`)}
              </option>
            ))}
          </select>
          <Button type="button" variant="outline" size="sm" onClick={() => setSteps((all) => [...all, newStep(adding)])}>
            <Plus size={14} />
            {t('actionButton.dialog.addStep')}
          </Button>
        </div>

        <p className="text-xs text-muted-foreground">{t('actionButton.dialog.variables')}</p>

        <DialogFooter>
          <Button type="button" variant="ghost" onClick={() => onOpenChange(false)}>
            {t('common:actions.cancel')}
          </Button>
          <Button type="button" onClick={save} disabled={!canSave}>
            {t('actionButton.dialog.save')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

interface StepCardProps {
  step: ActionStep
  index: number
  count: number
  choices: Choices | null
  previous: ActionStep | null
  problem: ReturnType<typeof stepProblem>
  captureBelow: () => TElement | null
  onChange: (step: ActionStep) => void
  onMove: (to: number) => void
  onRemove: () => void
}

function StepCard({ step, index, count, choices, previous, problem, captureBelow, onChange, onMove, onRemove }: StepCardProps) {
  const { t } = useTranslation('editor')
  const n = index + 1
  const title = isKnownStep(step) ? t(`actionButton.types.${step.type}`) : t('actionButton.step.unknownTitle')
  return (
    <li className="rounded-lg border border-border bg-muted/30 p-3" aria-label={t('actionButton.step.aria', { n, type: title })}>
      <div className="mb-2 flex items-center gap-1">
        <span className="text-xs text-muted-foreground">{t('actionButton.step.number', { n })}</span>
        <span className="flex-1 text-sm font-medium">{title}</span>
        <Button type="button" variant="ghost" size="icon-sm" disabled={index === 0} onClick={() => onMove(index - 1)} aria-label={t('actionButton.step.moveUp', { n })}>
          <ArrowUp size={14} />
        </Button>
        <Button type="button" variant="ghost" size="icon-sm" disabled={index === count - 1} onClick={() => onMove(index + 1)} aria-label={t('actionButton.step.moveDown', { n })}>
          <ArrowDown size={14} />
        </Button>
        <Button type="button" variant="ghost" size="icon-sm" onClick={onRemove} aria-label={t('actionButton.step.remove', { n })}>
          <Trash2 size={14} />
        </Button>
      </div>
      {isKnownStep(step) ? (
        <StepFields step={step} choices={choices} previous={previous} captureBelow={captureBelow} onChange={onChange} />
      ) : (
        <p className="text-xs text-muted-foreground">{t('actionButton.step.unknown')}</p>
      )}
      {problem && (
        <p role="alert" className="mt-2 text-xs text-destructive">
          {t(`actionButton.problems.${problem}`)}
        </p>
      )}
    </li>
  )
}

function Field({ label, children }: { label: string; children: (id: string) => React.ReactNode }) {
  const id = useId()
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="text-xs font-medium">
        {label}
      </label>
      {children(id)}
    </div>
  )
}

/** A page or database choice; a chosen one that is gone (deleted, or no
 *  longer visible) stays selected and says so. With `searchable`, a
 *  search field narrows the list (the chosen one always stays in it). */
function BlockSelect({
  id,
  value,
  blocks,
  placeholder,
  emptyOption,
  searchable,
  onChange,
}: {
  id: string
  value: string | undefined
  blocks: Block[] | undefined
  placeholder: string
  emptyOption?: string
  searchable?: boolean
  onChange: (id: string) => void
}) {
  const { t } = useTranslation('editor')
  const [query, setQuery] = useState('')
  const missing = !!value && !!blocks && !blocks.some((b) => b.id === value)
  const sorted = useMemo(() => {
    const needle = query.trim().toLowerCase()
    return [...(blocks ?? [])]
      .filter((b) => !needle || b.id === value || blockTitle(b).toLowerCase().includes(needle))
      .sort((a, b) => blockTitle(a).localeCompare(blockTitle(b)))
  }, [blocks, query, value])
  return (
    <>
      {searchable && (
        <input
          type="search"
          className={FIELD}
          value={query}
          placeholder={t('actionButton.fields.searchPage')}
          aria-label={t('actionButton.fields.searchPage')}
          onChange={(e) => setQuery(e.target.value)}
          disabled={!blocks}
        />
      )}
      <select id={id} className={FIELD} value={value ?? ''} onChange={(e) => onChange(e.target.value)} disabled={!blocks}>
        <option value="">{emptyOption ?? placeholder}</option>
        {missing && <option value={value}>{t('actionButton.fields.missingOption')}</option>}
        {sorted.map((b) => (
          <option key={b.id} value={b.id}>
            {blockTitle(b)}
          </option>
        ))}
      </select>
      {missing && <p className="text-xs text-destructive">{t('actionButton.fields.missing')}</p>}
    </>
  )
}

function TargetFields({
  type,
  target,
  pages,
  onChange,
}: {
  type: StepType
  target: Target
  pages: Block[] | undefined
  onChange: (target: Target) => void
}) {
  const { t } = useTranslation('editor')
  const kinds = TARGETS_OF[type] ?? []
  const choose = (kind: TargetKind) => {
    if (kind === 'page') onChange({ kind, pageId: '' })
    else if (kind === 'url') onChange({ kind, url: 'https://' })
    else onChange({ kind })
  }
  return (
    <>
      <Field label={t('actionButton.fields.target')}>
        {(id) => (
          <select id={id} className={FIELD} value={target.kind} onChange={(e) => choose(e.target.value as TargetKind)}>
            {kinds.map((kind) => (
              <option key={kind} value={kind}>
                {kind === 'here' && type === 'setProperty'
                  ? t('actionButton.targets.hereEntry')
                  : t(`actionButton.targets.${kind}`)}
              </option>
            ))}
          </select>
        )}
      </Field>
      {target.kind === 'page' && (
        <Field label={t('actionButton.fields.page')}>
          {(id) => (
            <BlockSelect
              id={id}
              value={target.pageId}
              blocks={pages}
              searchable
              placeholder={t('actionButton.fields.pickPage')}
              onChange={(pageId) => onChange({ kind: 'page', pageId })}
            />
          )}
        </Field>
      )}
      {target.kind === 'url' && (
        <Field label={t('actionButton.fields.url')}>
          {(id) => (
            <input id={id} type="url" className={FIELD} value={target.url} onChange={(e) => onChange({ kind: 'url', url: e.target.value })} />
          )}
        </Field>
      )}
    </>
  )
}

/** One value field shaped by its column's type. */
function ValueInput({ id, property, value, onChange }: { id: string; property: Property | undefined; value: unknown; onChange: (v: unknown) => void }) {
  const { t } = useTranslation('editor')
  if (property?.type === 'boolean') {
    return <input id={id} type="checkbox" checked={value === true} onChange={(e) => onChange(e.target.checked)} />
  }
  const placeholder =
    property?.type === 'date'
      ? t('actionButton.fields.datePlaceholder')
      : property?.type === 'multi-select'
        ? t('actionButton.fields.tagsPlaceholder')
        : t('actionButton.fields.valuePlaceholder')
  return (
    <input
      id={id}
      className={FIELD}
      value={cellText(value)}
      placeholder={placeholder}
      onChange={(e) => onChange(cellValue(property?.type, e.target.value))}
    />
  )
}

function ValuesEditor({ schema, values, onChange }: { schema: Property[]; values: Record<string, unknown>; onChange: (v: Record<string, unknown>) => void }) {
  const { t } = useTranslation('editor')
  const columns = writable(schema)
  const unused = columns.filter((c) => !(c.name in values))
  return (
    <div className="flex flex-col gap-2">
      <span className="text-xs font-medium">{t('actionButton.fields.values')}</span>
      {Object.entries(values).map(([name, value]) => {
        const property = columns.find((c) => c.name === name)
        return (
          <div key={name} className="flex items-center gap-2">
            <Field label={name}>
              {(id) => (
                <ValueInput id={id} property={property} value={value} onChange={(v) => onChange({ ...values, [name]: v })} />
              )}
            </Field>
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              className="self-end"
              aria-label={t('actionButton.fields.removeValue', { name })}
              onClick={() => {
                const next = { ...values }
                delete next[name]
                onChange(next)
              }}
            >
              <Trash2 size={14} />
            </Button>
          </div>
        )
      })}
      {unused.length > 0 && (
        <select
          className={FIELD}
          aria-label={t('actionButton.fields.addValue')}
          value=""
          onChange={(e) => {
            const column = columns.find((c) => c.name === e.target.value)
            if (column) onChange({ ...values, [column.name]: column.type === 'boolean' ? true : '' })
          }}
        >
          <option value="">{t('actionButton.fields.addValue')}</option>
          {unused.map((c) => (
            <option key={c.name} value={c.name}>
              {c.name}
            </option>
          ))}
        </select>
      )}
    </div>
  )
}

function StepFields({
  step,
  choices,
  previous,
  captureBelow,
  onChange,
}: {
  step: KnownStep
  choices: Choices | null
  previous: ActionStep | null
  captureBelow: () => TElement | null
  onChange: (step: ActionStep) => void
}) {
  const { t } = useTranslation('editor')
  const [nothingBelow, setNothingBelow] = useState(false)
  const pages = choices?.pages
  const databases = choices?.databases
  switch (step.type) {
    case 'insertTemplate':
      return (
        <div className="flex flex-col gap-2">
          <Field label={t('actionButton.fields.template')}>
            {(id) => (
              <BlockSelect
                id={id}
                value={step.templateId}
                blocks={pages}
                searchable
                placeholder={t('actionButton.fields.pickPage')}
                onChange={(templateId) => onChange({ ...step, templateId })}
              />
            )}
          </Field>
          <p className="text-xs text-muted-foreground">{t('actionButton.fields.templateLive')}</p>
          <TargetFields type={step.type} target={step.target} pages={pages} onChange={(target) => onChange({ ...step, target })} />
        </div>
      )
    case 'insertContent':
      return (
        <div className="flex flex-col gap-2">
          <TargetFields type={step.type} target={step.target} pages={pages} onChange={(target) => onChange({ ...step, target })} />
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-xs text-muted-foreground">
              {t('actionButton.fields.contentCount', { count: step.content.length })}
            </span>
            <Button
              type="button"
              variant="outline"
              size="xs"
              onClick={() => {
                const below = captureBelow()
                setNothingBelow(!below)
                if (below) onChange({ ...step, content: [below] })
              }}
            >
              {t('actionButton.fields.capture')}
            </Button>
          </div>
          {nothingBelow && <p className="text-xs text-muted-foreground">{t('actionButton.fields.nothingBelow')}</p>}
        </div>
      )
    case 'createEntry': {
      const database = databases?.find((d) => d.id === step.databaseId)
      return (
        <div className="flex flex-col gap-2">
          <Field label={t('actionButton.fields.database')}>
            {(id) => (
              <BlockSelect
                id={id}
                value={step.databaseId}
                blocks={databases}
                placeholder={t('actionButton.fields.pickDatabase')}
                onChange={(databaseId) => onChange({ ...step, databaseId, values: {} })}
              />
            )}
          </Field>
          <Field label={t('actionButton.fields.title')}>
            {(id) => (
              <input
                id={id}
                className={FIELD}
                value={step.title ?? ''}
                placeholder={t('actionButton.fields.titlePlaceholder')}
                onChange={(e) => onChange({ ...step, title: e.target.value || undefined })}
              />
            )}
          </Field>
          {database && <ValuesEditor schema={schemaOf(database)} values={step.values} onChange={(values) => onChange({ ...step, values })} />}
        </div>
      )
    }
    case 'duplicatePage':
      return (
        <div className="flex flex-col gap-2">
          <Field label={t('actionButton.fields.template')}>
            {(id) => (
              <BlockSelect
                id={id}
                value={step.templateId}
                blocks={pages}
                searchable
                placeholder={t('actionButton.fields.pickPage')}
                onChange={(templateId) => onChange({ ...step, templateId })}
              />
            )}
          </Field>
          <Field label={t('actionButton.fields.parent')}>
            {(id) => (
              <BlockSelect
                id={id}
                value={step.parentId}
                blocks={pages}
                searchable
                placeholder={t('actionButton.fields.pickPage')}
                emptyOption={t('actionButton.fields.parentSame')}
                onChange={(parentId) => onChange({ ...step, parentId: parentId || undefined })}
              />
            )}
          </Field>
          <Field label={t('actionButton.fields.title')}>
            {(id) => (
              <input
                id={id}
                className={FIELD}
                value={step.title ?? ''}
                placeholder={t('actionButton.fields.titlePlaceholder')}
                onChange={(e) => onChange({ ...step, title: e.target.value || undefined })}
              />
            )}
          </Field>
        </div>
      )
    case 'setProperty': {
      // The entry's columns when they are known: this entry's database,
      // or the one the previous step creates an entry in.
      const database =
        step.target.kind === 'here'
          ? choices?.hostDatabase
          : previous?.type === 'createEntry'
            ? databases?.find((d) => d.id === (previous as { databaseId: string }).databaseId)
            : null
      const columns = writable(schemaOf(database))
      const property = columns.find((c) => c.name === step.property)
      return (
        <div className="flex flex-col gap-2">
          <TargetFields type={step.type} target={step.target} pages={pages} onChange={(target) => onChange({ ...step, target })} />
          <Field label={t('actionButton.fields.property')}>
            {(id) =>
              columns.length > 0 ? (
                <select id={id} className={FIELD} value={step.property} onChange={(e) => onChange({ ...step, property: e.target.value, value: '' })}>
                  <option value="">{t('actionButton.fields.pickProperty')}</option>
                  {step.property && !property && <option value={step.property}>{step.property}</option>}
                  {columns.map((c) => (
                    <option key={c.name} value={c.name}>
                      {c.name}
                    </option>
                  ))}
                </select>
              ) : (
                <input id={id} className={FIELD} value={step.property} onChange={(e) => onChange({ ...step, property: e.target.value })} />
              )
            }
          </Field>
          <Field label={t('actionButton.fields.value')}>
            {(id) => <ValueInput id={id} property={property} value={step.value} onChange={(value) => onChange({ ...step, value })} />}
          </Field>
        </div>
      )
    }
    case 'open':
      return <TargetFields type={step.type} target={step.target} pages={pages} onChange={(target) => onChange({ ...step, target })} />
  }
}
