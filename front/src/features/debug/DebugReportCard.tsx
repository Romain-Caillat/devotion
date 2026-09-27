import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { useTranslation } from 'react-i18next'
import { GripHorizontal, Plus, X } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Textarea } from '@/components/ui/textarea'
import { DEBUG_UI_ATTR, shortLabel, type ElementInfo, type ElementRect } from './describeElement'

export interface PickedElement {
  key: number
  el: Element
  info: ElementInfo
}

const MARGIN = 16
const MAX_WIDTH = 384

type Point = { x: number; y: number }

function overlaps(a: ElementRect, b: ElementRect) {
  return a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

/** A corner of the window that leaves the chosen elements visible. */
function dock(size: { width: number; height: number }, targets: ElementRect[]): Point {
  const right = window.innerWidth - size.width - MARGIN
  const bottom = window.innerHeight - size.height - MARGIN
  const corners: Point[] = [
    { x: right, y: bottom },
    { x: MARGIN, y: bottom },
    { x: right, y: MARGIN },
    { x: MARGIN, y: MARGIN },
  ]
  const free = corners.find((c) => targets.every((t) => !overlaps({ ...c, ...size }, t)))
  const at = free ?? corners[0]
  return { x: Math.max(MARGIN, at.x), y: Math.max(MARGIN, at.y) }
}

/**
 * The report being written: the chosen elements (outlined on the page),
 * more to add, a text for what should change, Send and Cancel. Docked
 * in a corner that keeps the elements in view; the grip moves it.
 */
export function DebugReportCard({
  picked,
  picking,
  sending,
  consoleCount,
  onAdd,
  onRemove,
  onSend,
  onCancel,
}: {
  picked: PickedElement[]
  picking: boolean
  sending: boolean
  consoleCount: number
  onAdd: () => void
  onRemove: (key: number) => void
  onSend: (prompt: string) => void
  onCancel: () => void
}) {
  const { t } = useTranslation('debug')
  const promptId = useId()
  const cardRef = useRef<HTMLDivElement>(null)
  const [prompt, setPrompt] = useState('')
  const [dragged, setDragged] = useState<Point | null>(null)
  const [size, setSize] = useState({ width: MAX_WIDTH, height: 320 })
  // Outlines follow the elements when the page scrolls or resizes.
  const [, setTick] = useState(0)

  useEffect(() => {
    const bump = () => setTick((n) => n + 1)
    window.addEventListener('scroll', bump, true)
    window.addEventListener('resize', bump)
    return () => {
      window.removeEventListener('scroll', bump, true)
      window.removeEventListener('resize', bump)
    }
  }, [])

  useLayoutEffect(() => {
    const el = cardRef.current
    if (!el) return
    const width = el.offsetWidth || MAX_WIDTH
    const height = el.offsetHeight || 320
    if (width !== size.width || height !== size.height) setSize({ width, height })
  })

  const rects = picked.map((p) => {
    const r = p.el.isConnected ? p.el.getBoundingClientRect() : null
    return r ? { x: r.left, y: r.top, width: r.width, height: r.height } : p.info.rect
  })
  const position = dragged ?? dock(size, rects)

  const startDrag = (e: React.PointerEvent) => {
    e.preventDefault()
    const origin = { x: e.clientX - position.x, y: e.clientY - position.y }
    const move = (ev: PointerEvent) => {
      const x = Math.min(Math.max(0, ev.clientX - origin.x), window.innerWidth - size.width)
      const y = Math.min(Math.max(0, ev.clientY - origin.y), window.innerHeight - 40)
      setDragged({ x, y })
    }
    const up = () => {
      window.removeEventListener('pointermove', move)
      window.removeEventListener('pointerup', up)
    }
    window.addEventListener('pointermove', move)
    window.addEventListener('pointerup', up)
  }

  return createPortal(
    <div {...{ [DEBUG_UI_ATTR]: '' }}>
      {rects.map((r, i) => (
        <div
          key={picked[i].key}
          aria-hidden
          className="pointer-events-none fixed z-[2147483645] rounded-sm border-2 border-dashed border-amber-500"
          style={{ left: r.x, top: r.y, width: r.width, height: r.height }}
        >
          <span className="absolute -top-5 left-0 rounded bg-amber-500 px-1 font-mono text-[10px] leading-4 text-white">
            {i + 1}
          </span>
        </div>
      ))}
      <div
        ref={cardRef}
        role="dialog"
        aria-label={t('card.title')}
        className="fixed z-[2147483647] flex max-h-[calc(100dvh-2rem)] w-[min(24rem,calc(100vw-2rem))] flex-col rounded-lg border border-border bg-popover text-popover-foreground shadow-xl"
        style={{ left: position.x, top: position.y }}
      >
        <div
          onPointerDown={startDrag}
          className="flex cursor-move touch-none items-center gap-2 border-b border-border px-3 py-2"
        >
          <GripHorizontal size={14} className="text-muted-foreground" aria-label={t('card.move')} />
          <h2 className="flex-1 text-sm font-semibold">{t('card.title')}</h2>
        </div>
        <div className="min-h-0 flex-1 space-y-3 overflow-y-auto p-3">
          <ol className="space-y-1.5">
            {picked.map((p, i) => (
              <li key={p.key} className="flex items-start gap-2 rounded-md bg-muted/60 px-2 py-1.5 text-xs">
                <span className="mt-0.5 font-mono text-amber-600">{i + 1}</span>
                <div className="min-w-0 flex-1">
                  <p className="truncate font-mono">{shortLabel(p.info)}</p>
                  {p.info.components[0] && (
                    <p className="truncate text-muted-foreground">{p.info.components.slice(0, 3).join(' ‹ ')}</p>
                  )}
                  {p.info.text && <p className="truncate text-muted-foreground">{t('card.text', { text: p.info.text })}</p>}
                  <p className="truncate font-mono text-[10px] text-muted-foreground" title={p.info.path}>
                    {p.info.path}
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => onRemove(p.key)}
                  aria-label={t('card.remove', { name: shortLabel(p.info) })}
                  className="rounded p-0.5 text-muted-foreground hover:bg-background hover:text-foreground pointer-coarse:p-2"
                >
                  <X size={14} />
                </button>
              </li>
            ))}
          </ol>
          <Button type="button" variant="outline" size="sm" onClick={onAdd} disabled={picking}>
            <Plus size={14} aria-hidden />
            {picking ? t('card.picking') : t('card.addElement')}
          </Button>
          <div className="space-y-1">
            <label htmlFor={promptId} className="text-xs font-medium">
              {t('card.promptLabel')}
            </label>
            <Textarea
              id={promptId}
              value={prompt}
              onChange={(e) => setPrompt(e.target.value)}
              placeholder={t('card.promptPlaceholder')}
              className="max-h-48 min-h-20"
            />
          </div>
          <p className="text-[11px] text-muted-foreground">{t('card.attached', { count: consoleCount })}</p>
        </div>
        <div className="flex justify-end gap-2 border-t border-border px-3 py-2">
          <Button type="button" variant="ghost" size="sm" onClick={onCancel}>
            {t('card.cancel')}
          </Button>
          <Button
            type="button"
            size="sm"
            disabled={sending || picked.length === 0}
            onClick={() => onSend(prompt)}
          >
            {sending ? t('card.sending') : t('card.send')}
          </Button>
        </div>
      </div>
    </div>,
    document.body,
  )
}
