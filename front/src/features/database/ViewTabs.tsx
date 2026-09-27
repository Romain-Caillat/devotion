import { useEffect, useRef, useState } from 'react'
import {
  CalendarDays,
  Columns3,
  GanttChart,
  LayoutGrid,
  Plus,
  Table2,
  type LucideIcon,
} from 'lucide-react'
import {
  ALL_VIEW_TYPES,
  VIEW_TYPE_LABELS,
  parseViewConfig,
  viewName,
  type Block,
  type Property,
  type ViewType,
} from '@/lib/types'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { ItemMenu, ItemMenuItem, ItemMenuSeparator } from '@/components/ui/item-menu'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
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

const VIEW_TYPE_ICONS: Record<ViewType, LucideIcon> = {
  table: Table2,
  kanban: Columns3,
  calendar: CalendarDays,
  gallery: LayoutGrid,
  timeline: GanttChart,
}

/** Management actions on the views of a database. Absent on read-only
 *  surfaces, where the strip only switches between views. */
export interface ViewTabsActions {
  onCreate: (viewType: ViewType) => void
  onRename: (view: Block, name: string) => void
  onDuplicate: (view: Block) => void
  onMove: (view: Block, direction: -1 | 1) => void
  onDelete: (view: Block) => void
}

interface ViewTabsProps {
  views: Block[]
  activeViewId: string
  schema: Property[]
  onSelect: (viewId: string) => void
  actions?: ViewTabsActions
}

/** Precondition hint for a presentation, surfaced as the tab's title. */
function presentationHint(viewType: ViewType, schema: Property[]): string | undefined {
  if (viewType === 'kanban' && !schema.some((p) => p.type === 'select')) {
    return 'Add a Select column to enable Kanban.'
  }
  if ((viewType === 'calendar' || viewType === 'timeline') && !schema.some((p) => p.type === 'date')) {
    return `Add a Date column to enable ${VIEW_TYPE_LABELS[viewType]}.`
  }
  return undefined
}

/**
 * `databases/manage-named-views` — the strip of named views of one
 * database. One tab per view, in the database's order; any number of
 * views, several of the same presentation included. The "+" menu adds a
 * view in any presentation. Each tab has its item menu (right-click,
 * long press, Shift+F10): rename, duplicate, move, delete.
 * Double-clicking a tab also renames it.
 */
export function ViewTabs({ views, activeViewId, schema, onSelect, actions }: ViewTabsProps) {
  const [renamingId, setRenamingId] = useState<string | null>(null)
  const [pendingDelete, setPendingDelete] = useState<Block | null>(null)
  // Rename moves focus to its field, which commits on blur: the closing
  // menu must not pull focus back to the tab (after its exit animation,
  // so possibly after the field took focus). Every other action does
  // return focus to the tab.
  const renameChosen = useRef(false)
  const renaming = renamingId ? (views.find((v) => v.id === renamingId) ?? null) : null

  // The tab list holds tabs only (ARIA: a tablist owns nothing but
  // tabs); the rename field and "+" sit after it. Many views scroll
  // sideways without a visible scrollbar (TabsList `scrollable`).
  return (
    <div className="flex min-w-0 items-center gap-0.5">
      <Tabs value={activeViewId} onValueChange={(v) => onSelect(String(v))} className="min-w-0">
        <TabsList
          variant="line"
          scrollable
          className="h-8 pointer-coarse:h-11"
          aria-label="Database views"
        >
          {views.map((view, index) => {
            const viewType = parseViewConfig(view.properties).viewType
            const Icon = VIEW_TYPE_ICONS[viewType]
            const tab = (
              <TabsTrigger
                key={view.id}
                value={view.id}
                title={presentationHint(viewType, schema)}
                className="gap-1.5 px-2.5 text-xs"
                onDoubleClick={
                  actions
                    ? () => {
                        onSelect(view.id)
                        setRenamingId(view.id)
                      }
                    : undefined
                }
              >
                <Icon size={13} aria-hidden />
                <span className="max-w-[160px] truncate">{viewName(view)}</span>
              </TabsTrigger>
            )
            if (!actions) return tab
            return (
              <ItemMenu
                key={view.id}
                render={tab}
                finalFocus={() => {
                  const back = !renameChosen.current
                  renameChosen.current = false
                  return back
                }}
              >
                <ItemMenuItem
                  onClick={() => {
                    renameChosen.current = true
                    onSelect(view.id)
                    setRenamingId(view.id)
                  }}
                >
                  Rename
                </ItemMenuItem>
                <ItemMenuItem onClick={() => actions.onDuplicate(view)}>Duplicate</ItemMenuItem>
                <ItemMenuItem disabled={index === 0} onClick={() => actions.onMove(view, -1)}>
                  Move left
                </ItemMenuItem>
                <ItemMenuItem
                  disabled={index === views.length - 1}
                  onClick={() => actions.onMove(view, 1)}
                >
                  Move right
                </ItemMenuItem>
                <ItemMenuSeparator />
                <ItemMenuItem
                  variant="destructive"
                  disabled={views.length <= 1}
                  onClick={() => setPendingDelete(view)}
                >
                  Delete
                </ItemMenuItem>
              </ItemMenu>
            )
          })}
        </TabsList>
      </Tabs>
      {actions && renaming && (
        <RenameInput
          key={renaming.id}
          initial={viewName(renaming)}
          onDone={(next) => {
            setRenamingId(null)
            if (next !== null && next !== viewName(renaming)) actions.onRename(renaming, next)
          }}
        />
      )}
      {actions && (
        <DropdownMenu>
          <DropdownMenuTrigger
            type="button"
            aria-label="Add a view"
            className="shrink-0 rounded p-1 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-1 focus:ring-ring"
          >
            <Plus size={14} aria-hidden />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start" className="min-w-[160px]">
            {ALL_VIEW_TYPES.map((viewType) => {
              const Icon = VIEW_TYPE_ICONS[viewType]
              return (
                <DropdownMenuItem key={viewType} onClick={() => actions.onCreate(viewType)}>
                  <Icon size={14} aria-hidden />
                  {VIEW_TYPE_LABELS[viewType]}
                </DropdownMenuItem>
              )
            })}
          </DropdownMenuContent>
        </DropdownMenu>
      )}
      {actions && (
        <AlertDialog
          open={pendingDelete !== null}
          onOpenChange={(open) => {
            if (!open) setPendingDelete(null)
          }}
        >
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>Delete this view?</AlertDialogTitle>
              <AlertDialogDescription>
                {pendingDelete
                  ? `"${viewName(pendingDelete)}" and its filters, sorts and grouping will be removed. The entries of the database are not affected.`
                  : ''}
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>Cancel</AlertDialogCancel>
              <AlertDialogAction
                variant="destructive"
                onClick={() => {
                  if (pendingDelete) actions.onDelete(pendingDelete)
                  setPendingDelete(null)
                }}
              >
                Delete
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      )}
    </div>
  )
}

/** Inline name editor: Enter or blur commits, Escape cancels. Reports
 *  `null` on cancel or on an empty name (the old name stays). */
function RenameInput({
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
      aria-label="View name"
      value={value}
      maxLength={100}
      onChange={(e) => setValue(e.target.value)}
      onBlur={() => finish(value.trim() || null)}
      onKeyDown={(e) => {
        if (e.key === 'Enter') {
          e.preventDefault()
          finish(value.trim() || null)
        } else if (e.key === 'Escape') {
          e.preventDefault()
          finish(null)
        }
      }}
      className="h-7 w-36 shrink-0 rounded border border-border bg-background px-2 text-xs"
    />
  )
}
