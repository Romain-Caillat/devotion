import { useEffect, useMemo, useState } from 'react'
import { getIncomingRelations } from '@/lib/api'
import {
  AGGREGATE_LABELS,
  ALL_AGGREGATES,
  aggregateNeedsProperty,
  type Aggregate,
  type Block,
  type Property,
  type RollupConfig,
} from '@/lib/types'
import { blockTitle, errorMessage } from '@/lib/utils'

/**
 * `databases/compute-columns` — the definition fields of the two
 * computed column types, rendered inside `PropertyEditor`.
 */

interface FormulaFieldProps {
  value: string
  onChange: (next: string) => void
}

export function FormulaField({ value, onChange }: FormulaFieldProps) {
  return (
    <div className="flex flex-col gap-1 text-xs">
      <label className="flex flex-col gap-1">
        <span className="font-medium text-foreground">Formula</span>
        <textarea
          value={value}
          onChange={(e) => onChange(e.target.value)}
          placeholder='prop("Price") * prop("Quantity")'
          rows={3}
          maxLength={2000}
          spellCheck={false}
          className="rounded border border-input bg-background px-2 py-1 font-mono text-xs focus:outline-none focus:ring-1 focus:ring-ring"
          aria-label="Formula"
        />
      </label>
      <details className="text-[11px] text-muted-foreground">
        <summary className="cursor-pointer">Formula help</summary>
        <ul className="mt-1 list-disc space-y-0.5 pl-4">
          <li>
            Read a column with <code>prop("Name")</code>.
          </li>
          <li>
            Math: <code>+ - * /</code>, <code>round(x, 2)</code>, <code>floor</code>,{' '}
            <code>ceil</code>, <code>abs</code>, <code>min</code>, <code>max</code>
          </li>
          <li>
            Conditions: <code>if prop("Done") {'{ 0 }'} else {'{ 1 }'}</code>,{' '}
            <code>{'== != < > && || !'}</code>, <code>empty(x)</code>
          </li>
          <li>
            Text: <code>+</code> joins, <code>upper</code>, <code>lower</code>, <code>trim</code>,{' '}
            <code>length</code>, <code>contains</code>, <code>text</code>, <code>number</code>
          </li>
          <li>
            Dates: <code>today()</code>, <code>now()</code>,{' '}
            <code>date_between(prop("Due"), today(), "days")</code>,{' '}
            <code>date_add(d, 1, "months")</code>, <code>format_date(d, "%d/%m/%Y")</code>
          </li>
        </ul>
      </details>
    </div>
  )
}

interface RollupSource {
  key: string
  collection: Block
  relation: string
  schema: Property[]
}

interface RollupFieldProps {
  /** The database the rollup column belongs to. */
  collectionId: string
  value: RollupConfig | undefined
  onChange: (next: RollupConfig | undefined) => void
}

function schemaOf(block: Block): Property[] {
  const raw = block.properties.schema
  return Array.isArray(raw) ? (raw as Property[]) : []
}

/**
 * Rollup definition: which linked database (through which of its
 * relation columns), which of its columns, and how to aggregate.
 * Only databases whose relation points at this one are offered — a
 * rollup reads "the entries that link here".
 */
export function RollupField({ collectionId, value, onChange }: RollupFieldProps) {
  const [sources, setSources] = useState<RollupSource[] | null>(null)
  const [loadError, setLoadError] = useState<string | null>(null)

  useEffect(() => {
    let cancelled = false
    getIncomingRelations(collectionId)
      .then((blocks) => {
        if (cancelled) return
        const out: RollupSource[] = []
        for (const b of blocks) {
          const schema = schemaOf(b)
          for (const p of schema) {
            if (p.type === 'relation' && p.targetCollectionId === collectionId) {
              out.push({ key: `${b.id}::${p.name}`, collection: b, relation: p.name, schema })
            }
          }
        }
        setSources(out)
      })
      .catch((e) => {
        if (!cancelled) setLoadError(errorMessage(e, 'Failed to load linked databases'))
      })
    return () => {
      cancelled = true
    }
  }, [collectionId])

  const selectedKey = value ? `${value.sourceCollectionId}::${value.relationProperty}` : ''
  const selected = useMemo(
    () =>
      sources?.find(
        (s) => s.key.toLowerCase() === selectedKey.toLowerCase(),
      ) ?? null,
    [sources, selectedKey],
  )
  const fn: Aggregate = value?.function ?? 'count'
  // A rollup reads a stored column or a formula, never another rollup.
  const readable = (selected?.schema ?? []).filter((p) => p.type !== 'rollup')

  const emit = (patch: Partial<RollupConfig>) => {
    const base: RollupConfig = value ?? {
      sourceCollectionId: '',
      relationProperty: '',
      function: 'count',
    }
    const next: RollupConfig = { ...base, ...patch }
    if (!aggregateNeedsProperty(next.function)) delete next.targetProperty
    onChange(next.sourceCollectionId ? next : undefined)
  }

  if (loadError) {
    return <p className="text-[11px] text-destructive">{loadError}</p>
  }
  if (sources === null) {
    return <p className="text-[11px] text-muted-foreground">Loading linked databases…</p>
  }
  if (sources.length === 0) {
    return (
      <p className="text-[11px] text-muted-foreground">
        No database links to this one yet. Add a Relation column pointing here in another
        database (for example Tasks → Project), then come back.
      </p>
    )
  }

  return (
    <div className="flex flex-col gap-2 text-xs">
      <label className="flex flex-col gap-1">
        <span className="font-medium text-foreground">Linked entries</span>
        <select
          value={selected?.key ?? ''}
          onChange={(e) => {
            const s = sources.find((x) => x.key === e.target.value)
            if (!s) {
              onChange(undefined)
              return
            }
            emit({
              sourceCollectionId: s.collection.id,
              relationProperty: s.relation,
              targetProperty: undefined,
            })
          }}
          className="rounded border border-input bg-background px-2 py-1 text-sm"
          aria-label="Linked entries"
        >
          <option value="">Choose…</option>
          {sources.map((s) => (
            <option key={s.key} value={s.key}>
              {blockTitle(s.collection, 'Untitled database')} (via {s.relation})
            </option>
          ))}
        </select>
      </label>
      <label className="flex flex-col gap-1">
        <span className="font-medium text-foreground">Calculate</span>
        <select
          value={fn}
          onChange={(e) => emit({ function: e.target.value as Aggregate })}
          disabled={!selected}
          className="rounded border border-input bg-background px-2 py-1 text-sm disabled:opacity-50"
          aria-label="Rollup calculation"
        >
          {ALL_AGGREGATES.map((a) => (
            <option key={a} value={a}>
              {AGGREGATE_LABELS[a]}
            </option>
          ))}
        </select>
      </label>
      {aggregateNeedsProperty(fn) && (
        <label className="flex flex-col gap-1">
          <span className="font-medium text-foreground">Of column</span>
          <select
            value={
              readable.find(
                (p) => p.name.toLowerCase() === (value?.targetProperty ?? '').toLowerCase(),
              )?.name ?? ''
            }
            onChange={(e) => emit({ targetProperty: e.target.value || undefined })}
            disabled={!selected}
            className="rounded border border-input bg-background px-2 py-1 text-sm disabled:opacity-50"
            aria-label="Rollup column"
          >
            <option value="">Choose…</option>
            {readable.map((p) => (
              <option key={p.name} value={p.name}>
                {p.name}
              </option>
            ))}
          </select>
        </label>
      )}
    </div>
  )
}

/** `true` when a rollup definition is complete enough to save. */
export function isRollupComplete(cfg: RollupConfig | undefined): boolean {
  if (!cfg || !cfg.sourceCollectionId || !cfg.relationProperty) return false
  return !aggregateNeedsProperty(cfg.function) || !!cfg.targetProperty
}
