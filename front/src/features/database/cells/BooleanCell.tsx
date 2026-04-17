interface BooleanCellProps {
  value: unknown
  onCommit: (next: boolean) => void
  ariaLabel: string
  /** No-op flag for API symmetry with TextCell/NumberCell/DateCell —
   *  booleans commit on every toggle, so there is no "edit mode". */
  alwaysEditing?: boolean
}

/**
 * Boolean cell — native `<input type="checkbox">`.
 *
 * Toggling fires `onCommit` immediately; there is no read-mode /
 * edit-mode distinction because the commit gesture is a single click.
 */
export function BooleanCell({ value, onCommit, ariaLabel }: BooleanCellProps) {
  const checked = value === true
  return (
    <label className="flex h-full items-center justify-center px-2 py-1">
      <input
        type="checkbox"
        className="h-4 w-4 cursor-pointer rounded border border-input text-primary focus:ring-2 focus:ring-ring"
        checked={checked}
        aria-label={ariaLabel}
        onChange={(e) => onCommit(e.target.checked)}
      />
    </label>
  )
}
