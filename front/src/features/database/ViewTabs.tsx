import { useEffect, useRef, useState } from 'react'
import {
  CalendarDays,
  Columns3,
  GanttChart,
  LayoutGrid,
  MoreHorizontal,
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
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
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
 * view in any presentation; the options menu renames, duplicates, moves
 * and deletes the open view (double-clicking a tab also renames it).
 */
export function ViewTabs({ views, activeViewId, schema, onSelect, actions }: ViewTabsProps) {
  const [renamingId, setRenamingId] = useState<string | null>(null)
  const [pendingDelete, setPendingDelete] = useState<Block | null>(null)
  const activeIndex = views.findIndex((v) => v.id === activeViewId)
  const active = activeIndex >= 0 ? views[activeIndex] : null
  const renaming = renamingId ? (views.find((v) => v.id === renamingId) ?? null) : null

  // The tab list holds tabs only (ARIA: a tablist owns nothing but
  // tabs); the options menu, the rename field and "+" sit after it and
  // act on the open view.
  return (
    <div className="flex min-w-0 items-center gap-0.5">
      <Tabs value={activeViewId} onValueChange={(v) => onSelect(String(v))}>
        <TabsList variant="line" className="h-8 max-w-full overflow-x-auto pointer-coarse:h-11" aria-label="Database views">
          {views.map((view) => {
            const viewType = parseViewConfig(view.properties).viewType
            const Icon = VIEW_TYPE_ICONS[viewType]
            return (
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
      {actions && active && !renaming && (
        <DropdownMenu>
          <DropdownMenuTrigger
            type="button"
            aria-label={`Options for view ${viewName(active)}`}
            className="rounded p-1 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-1 focus:ring-ring"
          >
            <MoreHorizontal size={14} aria-hidden />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start" className="min-w-[160px]">
            <DropdownMenuItem onClick={() => setRenamingId(active.id)}>Rename</DropdownMenuItem>
            <DropdownMenuItem onClick={() => actions.onDuplicate(active)}>Duplicate</DropdownMenuItem>
            <DropdownMenuItem disabled={activeIndex === 0} onClick={() => actions.onMove(active, -1)}>
              Move left
            </DropdownMenuItem>
            <DropdownMenuItem
              disabled={activeIndex === views.length - 1}
              onClick={() => actions.onMove(active, 1)}
            >
              Move right
            </DropdownMenuItem>
            <DropdownMenuSeparator />
            <DropdownMenuItem
              variant="destructive"
              disabled={views.length <= 1}
              onClick={() => setPendingDelete(active)}
            >
              Delete
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      )}
      {actions && (
        <DropdownMenu>
          <DropdownMenuTrigger
            type="button"
            aria-label="Add a view"
            className="rounded p-1 text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus:ring-1 focus:ring-ring"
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
      className="h-7 w-36 rounded border border-border bg-background px-2 text-xs"
    />
  )
}
