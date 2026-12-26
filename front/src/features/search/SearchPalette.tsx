import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { Search, Sparkles, type LucideIcon } from 'lucide-react'
import { Command as CommandPrimitive } from 'cmdk'
import { BlockIcon } from '@/components/BlockIcon'
import { CommandGroup, CommandItem, CommandList, CommandShortcut } from '@/components/ui/command'
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog'
import { searchPages } from '@/lib/api'
import { isMac } from '@/lib/isMac'
import type { Block } from '@/lib/types'
import { blockKind, blockTitle } from '@/lib/utils'
import { findBlocks, matchesCommand } from './paletteMatch'

export type CommandGroupId = 'here' | 'create' | 'go' | 'app'

export interface PaletteCommand {
  id: string
  group: CommandGroupId
  label: string
  icon: LucideIcon
  /** Other words that find it. */
  keywords?: string
  shortcut?: string
  /** Shown only once something is typed. */
  whenTyped?: boolean
  /** Leaves the person where they were: the keyboard goes back there. */
  stays?: boolean
  run: () => void
}

const GROUPS: readonly CommandGroupId[] = ['here', 'create', 'go', 'app']

interface SearchPaletteProps {
  open: boolean
  onClose: () => void
  /** Everything in the sidebar's tree: found at once, without the server,
   *  which only searches pages. */
  pages?: Block[]
  recentPages?: Block[]
  commands?: PaletteCommand[]
  /** Title of the open page, naming the "here" commands. */
  hereTitle?: string
  // The full Block (not just the id): results can surface pages that are
  // not in the loaded tree, and the caller routes on `block.type`.
  onSelectPage: (target: Block) => void
  /** "Ask: <query>" opens the answer panel with the typed text. */
  onAsk?: (question: string) => void
}

/** Cmd+K: find a page, go to a screen, or act, from the keyboard. */
export function SearchPalette({ open, onClose, ...body }: SearchPaletteProps) {
  const { t } = useTranslation('search')
  // Whether what was chosen takes the focus elsewhere.
  const leaving = useRef(false)
  const cameFrom = useRef<HTMLElement | null>(null)
  // Before the field takes the focus.
  useLayoutEffect(() => {
    if (!open) return
    leaving.current = false
    cameFrom.current = document.activeElement as HTMLElement | null
  }, [open])
  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogContent
        showCloseButton={false}
        // The field's `autoFocus` is what opens an iPhone's keyboard: the
        // dialog's own focus comes too late after the tap, and would note
        // the field as the place to go back to.
        initialFocus={false}
        finalFocus={() => (leaving.current ? false : cameFrom.current)}
        className="top-[calc(env(safe-area-inset-top)+1rem)] translate-y-0 gap-0 overflow-hidden p-0 motion-reduce:animate-none! sm:max-w-[640px] md:top-[15vh]"
      >
        <DialogTitle className="sr-only">{t('palette.ariaLabel')}</DialogTitle>
        <PaletteBody
          {...body}
          choose={(action, stays = false) => {
            leaving.current = !stays
            onClose()
            action()
          }}
        />
      </DialogContent>
    </Dialog>
  )
}

function PaletteBody({
  pages = [],
  recentPages = [],
  commands = [],
  hereTitle,
  onSelectPage,
  onAsk,
  choose,
}: Omit<SearchPaletteProps, 'open' | 'onClose'> & {
  choose: (action: () => void, stays?: boolean) => void
}) {
  const { t } = useTranslation(['search', 'questions'])
  const [query, setQuery] = useState('')
  const [found, setFound] = useState<Block[]>([])
  const [status, setStatus] = useState<'idle' | 'loading' | 'failed'>('idle')
  const typed = query.trim()
  const [selected, setSelected] = useState('')
  // Whether the person picked a row themselves since they last typed.
  const picked = useRef(false)

  useEffect(() => {
    if (!typed) return
    let stale = false
    const timer = setTimeout(() => {
      searchPages(typed).then(
        (blocks) => {
          if (stale) return
          setFound(blocks)
          setStatus('idle')
        },
        () => {
          if (stale) return
          setFound([])
          setStatus('failed')
        },
      )
    }, 150)
    return () => {
      stale = true
      clearTimeout(timer)
    }
  }, [typed])

  const results = typed ? findBlocks(typed, pages, found) : []
  const shown = commands.filter((c) => (typed ? matchesCommand(typed, c.label, c.keywords) : !c.whenTyped))
  const empty = results.length === 0 && shown.length === 0

  // The server's answer lands above what was there: Enter goes to the first
  // result, unless a row was picked.
  const first = results[0]?.id
  useEffect(() => {
    if (first && !picked.current) setSelected(first)
  }, [first, found])
  const byId = new Map(pages.map((p) => [p.id, p]))

  const hint = (block: Block): string | null => {
    const kind = blockKind(block)
    if (kind !== 'page') return t(`palette.kind.${kind}`)
    const parent = block.parentId ? byId.get(block.parentId) : undefined
    return parent ? t('palette.inParent', { parent: blockTitle(parent) }) : null
  }
  const blockItem = (block: Block) => (
    <Item
      key={block.id}
      value={block.id}
      icon={<BlockIcon block={block} />}
      label={blockTitle(block)}
      hint={hint(block)}
      onSelect={() => choose(() => onSelectPage(block))}
    />
  )

  return (
    // The arrows and Enter only: Ctrl+K closes the palette.
    <CommandPrimitive
      shouldFilter={false}
      vimBindings={false}
      value={selected}
      onValueChange={setSelected}
      onPointerMove={() => (picked.current = true)}
      onKeyDown={(e) => {
        if (e.key.startsWith('Arrow')) picked.current = true
        // The shortcut shown beside "Ask": with something typed, it asks it.
        if (onAsk && typed && (e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === 'k') {
          e.preventDefault()
          // The shell's own handler would open an empty question.
          e.nativeEvent.stopImmediatePropagation()
          e.stopPropagation()
          choose(() => onAsk(typed))
        }
      }}
      label={t('palette.ariaLabel')}
      // The dialog is a grid: a long title would widen it past the screen.
      className="min-w-0"
    >
      <div className="flex items-center gap-2 border-b border-border px-3">
        <Search size={16} aria-hidden className="shrink-0 text-muted-foreground" />
        <CommandPrimitive.Input
          autoFocus
          value={query}
          onValueChange={(next) => {
            setQuery(next)
            picked.current = false
            // The answers to other words would sit among these.
            setFound([])
            setStatus(next.trim() ? 'loading' : 'idle')
          }}
          placeholder={t('palette.placeholder')}
          className="h-11 min-w-0 flex-1 bg-transparent text-sm outline-none placeholder:text-muted-foreground"
        />
        <Key>{t('palette.escapeKey')}</Key>
      </div>
      <CommandList className="max-h-[50dvh]">
        {results.length > 0 && (
          <CommandGroup heading={t('palette.resultsHeading')}>{results.map(blockItem)}</CommandGroup>
        )}
        {!typed && recentPages.length > 0 && (
          <CommandGroup heading={t('palette.recentHeading')}>{recentPages.slice(0, 5).map(blockItem)}</CommandGroup>
        )}
        {GROUPS.map((group) => {
          const items = shown.filter((c) => c.group === group)
          if (items.length === 0) return null
          return (
            <CommandGroup
              key={group}
              heading={
                group === 'here' ? t('palette.hereHeading', { title: hereTitle }) : t(`palette.${group}Heading`)
              }
            >
              {items.map((c) => (
                <Item
                  key={c.id}
                  value={`command:${c.id}`}
                  icon={<c.icon aria-hidden className="text-muted-foreground" />}
                  label={c.label}
                  shortcut={c.shortcut}
                  onSelect={() => choose(c.run, c.stays)}
                />
              ))}
            </CommandGroup>
          )
        })}
        {empty && typed && (
          <p role="status" className="px-3 py-6 text-center text-sm text-muted-foreground">
            {status === 'loading'
              ? t('palette.searching')
              : t(status === 'failed' ? 'palette.failed' : 'palette.noMatch', { query: typed })}
          </p>
        )}
        {!empty && status === 'failed' && (
          <p role="status" className="px-3 py-2 text-xs text-muted-foreground">
            {t('palette.failed')}
          </p>
        )}
        {/* Last, and not while a page may still come: Enter must open what
            was typed, not send it to the assistant. */}
        {onAsk && typed && !(empty && status === 'loading') && (
          <CommandGroup heading={t('palette.askHeading')}>
            <Item
              value="ask-devotion"
              icon={<Sparkles aria-hidden className="text-muted-foreground" />}
              label={t('palette.ask', { query: typed })}
              shortcut={isMac() ? t('questions:bar.shortcutMac') : t('questions:bar.shortcutOther')}
              onSelect={() => choose(() => onAsk(typed))}
            />
          </CommandGroup>
        )}
      </CommandList>
    </CommandPrimitive>
  )
}

function Key({ children }: { children: ReactNode }) {
  return (
    <kbd className="hidden shrink-0 rounded border border-border px-1.5 py-0.5 font-sans text-xs text-muted-foreground pointer-fine:inline-block">
      {children}
    </kbd>
  )
}

function Item({
  value,
  icon,
  label,
  hint,
  shortcut,
  onSelect,
}: {
  value: string
  icon: ReactNode
  label: string
  hint?: string | null
  shortcut?: string
  onSelect: () => void
}) {
  return (
    <CommandItem
      value={value}
      onSelect={onSelect}
      className="min-h-9 cursor-pointer data-selected:ring-1 data-selected:ring-foreground/50 data-selected:ring-inset pointer-coarse:min-h-11"
    >
      {icon}
      <span className="min-w-0 flex-1 truncate">{label}</span>
      <CommandShortcut className="max-w-[45%] shrink-0 truncate tracking-normal">
        {shortcut ? <Key>{shortcut}</Key> : hint}
      </CommandShortcut>
    </CommandItem>
  )
}
