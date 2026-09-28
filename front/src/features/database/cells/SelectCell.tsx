import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { useTranslation } from 'react-i18next'
import type { Property, SelectOption } from '@/lib/types'
import { OPTION_COLOR_CLASSES, ORPHAN_CHIP_CLASSES } from '../optionColors'

interface SelectCellProps {
  property: Property
  value: unknown
  onCommit: (next: string | null) => void
  ariaLabel: string
  alwaysEditing?: boolean
}

/**
 * Story 2.5 — Select cell with a searchable option picker.
 *
 * Read mode: coloured chip using `OPTION_COLOR_CLASSES`; orphan values
 * (stored cell no longer matching any option) render as a neutral chip
 * with a tooltip explaining the orphan state (AC12).
 *
 * Edit mode (click / Enter / alwaysEditing): inline popover with a
 * search input + option chips + a Clear button. `Enter` commits the
 * highlighted option, `Escape` closes, `Backspace` on an empty search
 * clears the cell.
 */
export function SelectCell({
  property,
  value,
  onCommit,
  ariaLabel,
  alwaysEditing,
}: SelectCellProps) {
  const { t } = useTranslation(['database', 'common'])
  const options: SelectOption[] = property.options ?? []
  const stored = typeof value === 'string' && value ? value : null

  const matchingOption = useMemo(
    () =>
      stored
        ? options.find((o) => o.name.toLowerCase() === stored.toLowerCase())
        : undefined,
    [options, stored],
  )

  const [editing, setEditing] = useState(alwaysEditing ?? false)
  const [search, setSearch] = useState('')
  const [highlightIdx, setHighlightIdx] = useState(0)
  // When `alwaysEditing` is true (InlineNewRow) we cannot unmount on
  // Escape / outside-click without breaking the parent's contract — the
  // cell is supposed to stay editable until the row commits. Instead we
  // hide the listbox via `dismissed` and re-show it the next time the
  // input gains focus or value.
  const [dismissed, setDismissed] = useState(false)
  const inputRef = useRef<HTMLInputElement>(null)
  const listboxRef = useRef<HTMLUListElement>(null)
  // Stable id to wire the combobox's `aria-controls` to its listbox.
  const listboxId = useId()
  // Portal position — listbox is rendered in document.body to escape
  // the table's `overflow-x-auto` container which would otherwise clip
  // its bottom edge.
  const [popupPos, setPopupPos] = useState<{ left: number; top: number; width: number } | null>(null)

  const filteredOptions = useMemo(() => {
    const q = search.trim().toLowerCase()
    if (!q) return options
    return options.filter((o) => o.name.toLowerCase().includes(q))
  }, [options, search])

  useEffect(() => {
    if (editing) {
      setSearch('')
      setHighlightIdx(0)
      setDismissed(false)
      requestAnimationFrame(() => inputRef.current?.focus())
    }
  }, [editing])

  // Outside-click dismiss for the portaled listbox. The listbox lives
  // in `document.body`, so the wrapper's onBlur cannot detect clicks on
  // option items reliably — we listen at the document level instead.
  useEffect(() => {
    if (!editing || dismissed) return
    const handler = (e: MouseEvent) => {
      const target = e.target as Node | null
      if (!target) return
      if (inputRef.current?.contains(target)) return
      if (listboxRef.current?.contains(target)) return
      setDismissed(true)
      if (!alwaysEditing) setEditing(false)
    }
    document.addEventListener('mousedown', handler)
    return () => document.removeEventListener('mousedown', handler)
  }, [editing, dismissed, alwaysEditing])

  useEffect(() => {
    if (highlightIdx >= filteredOptions.length) setHighlightIdx(0)
  }, [filteredOptions.length, highlightIdx])

  // Track the input position so the portaled listbox follows it on
  // initial render + window resize / scroll.
  useLayoutEffect(() => {
    if (!editing) {
      setPopupPos(null)
      return
    }
    const update = () => {
      const r = inputRef.current?.getBoundingClientRect()
      if (!r) return
      setPopupPos({ left: r.left, top: r.bottom + 4, width: r.width })
    }
    update()
    window.addEventListener('resize', update)
    window.addEventListener('scroll', update, true)
    return () => {
      window.removeEventListener('resize', update)
      window.removeEventListener('scroll', update, true)
    }
  }, [editing])

  const commit = (opt: SelectOption | null) => {
    onCommit(opt ? opt.name : null)
    if (!alwaysEditing) setEditing(false)
  }

  if (!editing) {
    return (
      <button
        type="button"
        className="w-full truncate px-2 py-1 text-left text-sm hover:bg-muted focus:outline-none focus:ring-2 focus:ring-ring"
        aria-label={ariaLabel}
        onClick={() => setEditing(true)}
      >
        {stored ? (
          <Chip option={matchingOption} label={stored} />
        ) : (
          <span className="text-muted-foreground">—</span>
        )}
      </button>
    )
  }

  return (
    <div
      className="relative w-full"
      onBlur={(e) => {
        // Close on focus leaving the wrapper entirely (popover + input).
        if (!e.currentTarget.contains(e.relatedTarget as Node | null) && !alwaysEditing) {
          setEditing(false)
        }
      }}
    >
      <input
        ref={inputRef}
        type="text"
        role="combobox"
        aria-label={ariaLabel}
        aria-expanded="true"
        aria-autocomplete="list"
        aria-controls={listboxId}
        className="w-full rounded border border-input bg-background px-2 py-1 text-sm focus:outline-none focus:ring-2 focus:ring-ring"
        value={search}
        placeholder={stored ?? t('cells.select.searchPlaceholder')}
        onFocus={() => setDismissed(false)}
        onChange={(e) => {
          // Re-show the listbox if the user starts typing again.
          if (dismissed) setDismissed(false)
          setSearch(e.target.value)
        }}
        onKeyDown={(e) => {
          if (e.key === 'ArrowDown') {
            e.preventDefault()
            setHighlightIdx((i) => Math.min(i + 1, filteredOptions.length - 1))
          } else if (e.key === 'ArrowUp') {
            e.preventDefault()
            setHighlightIdx((i) => Math.max(i - 1, 0))
          } else if (e.key === 'Enter') {
            e.preventDefault()
            const opt = filteredOptions[highlightIdx]
            if (opt) commit(opt)
          } else if (e.key === 'Escape') {
            e.preventDefault()
            // Always hide the listbox (even in alwaysEditing); only fully
            // exit edit mode when the parent allows it.
            setDismissed(true)
            if (!alwaysEditing) setEditing(false)
          } else if (e.key === 'Backspace' && search === '' && stored) {
            e.preventDefault()
            commit(null)
          }
        }}
      />
      {popupPos &&
        !dismissed &&
        options.length > 0 &&
        createPortal(
          <ul
            ref={listboxRef}
            id={listboxId}
            role="listbox"
            aria-label={t('cells.select.listAriaLabel', { name: property.name })}
            className="fixed z-50 max-h-56 overflow-y-auto rounded border border-border bg-popover p-1 shadow-md"
            style={{ left: popupPos.left, top: popupPos.top, width: popupPos.width }}
          >
            {filteredOptions.length === 0 && (
              <li className="px-2 py-1 text-xs text-muted-foreground">{t('common:search.noResults')}</li>
            )}
            {filteredOptions.map((opt, idx) => (
              <li
                key={opt.id}
                role="option"
                aria-selected={idx === highlightIdx}
                className={`cursor-pointer rounded px-2 py-1 text-sm ${
                  idx === highlightIdx ? 'bg-muted' : ''
                }`}
                onMouseEnter={() => setHighlightIdx(idx)}
                onMouseDown={(e) => {
                  // mousedown fires before blur — preserves focus/commit flow.
                  e.preventDefault()
                  commit(opt)
                }}
              >
                <Chip option={opt} label={opt.name} />
              </li>
            ))}
            {stored && (
              <li>
                <button
                  type="button"
                  className="w-full rounded px-2 py-1 text-left text-xs text-muted-foreground hover:bg-muted"
                  onMouseDown={(e) => {
                    e.preventDefault()
                    commit(null)
                  }}
                >
                  {t('cells.clearSelection')}
                </button>
              </li>
            )}
          </ul>,
          document.body,
        )}
      {popupPos &&
        !dismissed &&
        options.length === 0 &&
        createPortal(
          <div
            className="fixed z-50 rounded border border-border bg-popover p-2 text-xs text-muted-foreground shadow-md"
            style={{ left: popupPos.left, top: popupPos.top, width: popupPos.width }}
          >
            {t('cells.select.noOptions')}
          </div>,
          document.body,
        )}
    </div>
  )
}

interface ChipProps {
  option: SelectOption | undefined
  label: string
}

function Chip({ option, label }: ChipProps) {
  const { t } = useTranslation(['database', 'common'])
  const colourClass = option?.color
    ? OPTION_COLOR_CLASSES[option.color]
    : option
      ? OPTION_COLOR_CLASSES.gray
      : ORPHAN_CHIP_CLASSES
  const title = option
    ? undefined
    : t('cells.select.orphanTitle', { label })
  return (
    <span
      className={`inline-flex items-center rounded px-1.5 py-0.5 text-xs ${colourClass}`}
      title={title}
    >
      {label}
    </span>
  )
}
