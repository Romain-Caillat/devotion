import { useEffect, useRef, useState } from 'react'
import { Palette, Pencil, Trash2 } from 'lucide-react'

import { ItemMenu, ItemMenuItem, ItemMenuSeparator } from '@/components/ui/item-menu'
// The colour choice is a submenu of the same item menu (Base UI context
// menu parts), not another menu mechanism.
import {
  ContextMenuRadioGroup,
  ContextMenuRadioItem,
  ContextMenuSub,
  ContextMenuSubContent,
  ContextMenuSubTrigger,
} from '@/components/ui/context-menu'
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
import { OPTION_COLORS, type OptionColor, type SelectOption } from '@/lib/types'
import { OPTION_COLOR_CLASSES } from './optionColors'

interface KanbanColumnHeaderProps {
  /** `null` for the synthetic "(no value)" column. */
  option: SelectOption | null
  label: string
  headingId: string
  colorClass: string
  count: number
  orphan?: boolean
  onAddEntry: () => void
  /** Saves an edited option, or deletes it on `null`. Absent: no menu
   *  (read-only board, synthetic columns). */
  onEditOption?: (next: SelectOption | null) => void
}

const NO_COLOR = 'none'

function colorName(color: OptionColor): string {
  return color.charAt(0).toUpperCase() + color.slice(1)
}

/**
 * `platform/unify-item-menus` — a Kanban column header. On a real
 * option column it opens an item menu (right-click, long press,
 * Shift+F10 on the focused header): Rename (in place), Color, Delete
 * option (after a confirm: its cards keep their value and move to an
 * orphan column). There is no "Hide column": a view has nowhere to
 * remember a hidden option yet (it only hides properties).
 */
export function KanbanColumnHeader({
  option,
  label,
  headingId,
  colorClass,
  count,
  orphan,
  onAddEntry,
  onEditOption,
}: KanbanColumnHeaderProps) {
  const [renaming, setRenaming] = useState(false)
  const [confirmingDelete, setConfirmingDelete] = useState(false)
  // Rename opens a field that commits on blur: the closing menu must
  // not pull focus back to the header.
  const renameChosen = useRef(false)

  const header = (
    <div
      tabIndex={option && onEditOption && !renaming ? 0 : undefined}
      className="-m-1 flex items-center gap-2 rounded p-1 focus:outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      {renaming && option && onEditOption ? (
        <RenameField
          initial={option.name}
          onDone={(next) => {
            setRenaming(false)
            if (next !== null && next !== option.name) onEditOption({ ...option, name: next })
          }}
        />
      ) : (
        <span
          id={headingId}
          className={`inline-flex items-center rounded px-1.5 py-0.5 text-xs font-medium ${colorClass}`}
        >
          {label}
        </span>
      )}
      <span className="text-xs text-muted-foreground">· {count}</span>
      {!orphan && (
        <button
          type="button"
          className="ml-auto rounded px-1.5 py-0.5 text-xs text-muted-foreground pointer-coarse:min-h-11 pointer-coarse:min-w-11 hover:bg-muted hover:text-foreground focus:outline-none focus:ring-2 focus:ring-ring"
          aria-label={`Create entry in ${label}`}
          onClick={onAddEntry}
        >
          + New
        </button>
      )}
    </div>
  )

  if (!option || !onEditOption) return header

  return (
    <>
      <ItemMenu
        render={header}
        disabled={renaming}
        finalFocus={() => {
          const back = !renameChosen.current
          renameChosen.current = false
          return back
        }}
      >
        <ItemMenuItem
          onClick={() => {
            renameChosen.current = true
            // Open once the menu is gone: an open menu takes back the
            // focus the field asks for.
            setTimeout(() => setRenaming(true))
          }}
        >
          <Pencil size={14} aria-hidden />
          Rename
        </ItemMenuItem>
        <ContextMenuSub>
          <ContextMenuSubTrigger>
            <Palette size={14} aria-hidden />
            Color
          </ContextMenuSubTrigger>
          <ContextMenuSubContent className="min-w-[140px]">
            <ContextMenuRadioGroup
              value={option.color ?? NO_COLOR}
              onValueChange={(value) => {
                const color = value === NO_COLOR ? undefined : (value as OptionColor)
                if (color !== option.color) onEditOption({ ...option, color })
              }}
            >
              <ContextMenuRadioItem value={NO_COLOR} closeOnClick>
                <span
                  aria-hidden
                  className="h-3 w-3 rounded-full border border-border bg-background"
                />
                No color
              </ContextMenuRadioItem>
              {OPTION_COLORS.map((color) => (
                <ContextMenuRadioItem key={color} value={color} closeOnClick>
                  <span
                    aria-hidden
                    className={`h-3 w-3 rounded-full border border-border ${OPTION_COLOR_CLASSES[color]}`}
                  />
                  {colorName(color)}
                </ContextMenuRadioItem>
              ))}
            </ContextMenuRadioGroup>
          </ContextMenuSubContent>
        </ContextMenuSub>
        <ItemMenuSeparator />
        <ItemMenuItem variant="destructive" onClick={() => setConfirmingDelete(true)}>
          <Trash2 size={14} aria-hidden />
          Delete option
        </ItemMenuItem>
      </ItemMenu>
      <AlertDialog open={confirmingDelete} onOpenChange={setConfirmingDelete}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete this option?</AlertDialogTitle>
            <AlertDialogDescription>
              {`"${option.name}" is removed from the choices. Its ${count === 1 ? 'entry keeps' : 'entries keep'} the value and move to a separate "(orphan)" column until you pick another option.`}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              onClick={() => {
                setConfirmingDelete(false)
                onEditOption(null)
              }}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}

/** Inline option name editor: Enter or blur commits, Escape cancels.
 *  Reports `null` on cancel or on an empty name. */
function RenameField({
  initial,
  onDone,
}: {
  initial: string
  onDone: (next: string | null) => void
}) {
  const [value, setValue] = useState(initial)
  const ref = useRef<HTMLInputElement>(null)
  const done = useRef(false)

  useEffect(() => {
    ref.current?.focus()
    ref.current?.select()
  }, [])

  const finish = (next: string | null) => {
    if (done.current) return
    done.current = true
    onDone(next)
  }

  return (
    <input
      ref={ref}
      value={value}
      aria-label="Option name"
      // Server limit on an option name.
      maxLength={60}
      onChange={(e) => setValue(e.target.value)}
      onKeyDown={(e) => {
        // Keep the keys to the field: dnd-kit's keyboard sensor and the
        // board listen above it.
        e.stopPropagation()
        if (e.key === 'Enter') finish(value.trim() || null)
        if (e.key === 'Escape') finish(null)
      }}
      onBlur={() => finish(value.trim() || null)}
      className="h-6 min-w-0 flex-1 rounded border border-input bg-background px-1.5 text-xs focus:outline-none focus:ring-1 focus:ring-ring"
    />
  )
}
