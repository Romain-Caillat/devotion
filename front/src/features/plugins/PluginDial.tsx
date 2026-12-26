import { useEffect, useId, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { pluginText, type PluginPart } from '@/lib/plugins'
import { cn } from '@/lib/utils'
import type { RunAction } from './PluginParts'

/** What a dial sends, as documented in `docs/plugins.md`. */
type Gesture =
  | { kind: 'turn'; value: number }
  | { kind: 'tap' }
  | { kind: 'swipe'; value: 'left' | 'right' | 'up' | 'down' }

const NOTCH = 15 // degrees
const MAX_TURN = 20 // notches in one message
const SEND_MS = 150 // pause between two messages, turns add up meanwhile
const SCREEN = 0.74 // the screen's share of the diameter; the ring is around it
const SWIPE = 0.12 // of the diameter
const TAP_PX = 10
const TAP_MS = 600

const KEYS: Record<string, Gesture> = {
  // An arrow goes that way, so the finger would go the other.
  ArrowRight: { kind: 'swipe', value: 'left' },
  ArrowLeft: { kind: 'swipe', value: 'right' },
  ArrowUp: { kind: 'swipe', value: 'up' },
  ArrowDown: { kind: 'swipe', value: 'down' },
  '+': { kind: 'turn', value: 1 },
  '=': { kind: 'turn', value: 1 },
  '-': { kind: 'turn', value: -1 },
  Enter: { kind: 'tap' },
  ' ': { kind: 'tap' },
}

type Grip =
  | { on: 'ring'; pointer: number; angle: number; rest: number }
  | { on: 'screen'; pointer: number; x: number; y: number; at: number }

/** Where the pointer is from the centre, 1 being the edge. */
function place(e: React.PointerEvent<HTMLElement>) {
  const box = e.currentTarget.getBoundingClientRect()
  const x = e.clientX - box.left - box.width / 2
  const y = e.clientY - box.top - box.height / 2
  return { size: box.width, far: Math.hypot(x, y) / (box.width / 2), angle: (Math.atan2(y, x) * 180) / Math.PI }
}

/** Gestures leave one at a time and in order: a turn that waits would
 *  otherwise reach the app a swipe has just opened. */
function useGestures(send: (gesture: Gesture) => Promise<void>) {
  const waiting = useRef<Gesture[]>([])
  const busy = useRef(false)
  const latest = useRef(send)
  useEffect(() => {
    latest.current = send
  })
  useEffect(
    () => () => {
      waiting.current = []
    },
    [],
  )
  const flush = async () => {
    if (busy.current) return
    busy.current = true
    for (let next = waiting.current.shift(); next; next = waiting.current.shift()) {
      await Promise.all([latest.current(next), new Promise((done) => window.setTimeout(done, SEND_MS))])
    }
    busy.current = false
  }
  return (gesture: Gesture) => {
    const last = waiting.current.at(-1)
    if (gesture.kind === 'turn' && last?.kind === 'turn') {
      const value = Math.max(-MAX_TURN, Math.min(MAX_TURN, last.value + gesture.value))
      waiting.current[waiting.current.length - 1] = { kind: 'turn', value }
    } else {
      waiting.current.push(gesture)
    }
    void flush()
  }
}

/** A round screen in a ring that turns: handled like the real thing, with a
 *  finger, a mouse or the keyboard. The ring follows the finger at once; the
 *  screen shows what the plugin answers. */
export function PluginDial({ part, run }: { part: Extract<PluginPart, { type: 'dial' }>; run: RunAction }) {
  const { t, i18n } = useTranslation('plugins')
  const hint = useId()
  const grip = useRef<Grip | null>(null)
  const [held, setHeld] = useState<Grip['on'] | null>(null)
  const [turned, setTurned] = useState(0)
  const [slide, setSlide] = useState({ x: 0, y: 0 })
  const gesture = useGestures((value) => run(part.action, part.key, value))

  const release = () => {
    grip.current = null
    setHeld(null)
    setSlide({ x: 0, y: 0 })
  }

  const down = (e: React.PointerEvent<HTMLElement>) => {
    if (grip.current || e.button !== 0) return
    const { far, angle } = place(e)
    e.currentTarget.setPointerCapture?.(e.pointerId)
    grip.current =
      far > SCREEN
        ? { on: 'ring', pointer: e.pointerId, angle, rest: 0 }
        : { on: 'screen', pointer: e.pointerId, x: e.clientX, y: e.clientY, at: e.timeStamp }
    setHeld(grip.current.on)
  }

  const move = (e: React.PointerEvent<HTMLElement>) => {
    const g = grip.current
    if (!g || g.pointer !== e.pointerId) return
    const { size, angle } = place(e)
    if (g.on === 'screen') {
      const pull = (d: number) => Math.max(-0.08, Math.min(0.08, (d / size) * 0.4)) * size
      setSlide({ x: pull(e.clientX - g.x), y: pull(e.clientY - g.y) })
      return
    }
    // The short way round, also across the left side where the angle jumps.
    const by = ((angle - g.angle + 540) % 360) - 180
    g.angle = angle
    g.rest += by
    setTurned((d) => d + by)
    const notches = Math.trunc(g.rest / NOTCH)
    if (notches === 0) return
    g.rest -= notches * NOTCH
    navigator.vibrate?.(8)
    gesture({ kind: 'turn', value: notches })
  }

  const up = (e: React.PointerEvent<HTMLElement>) => {
    const g = grip.current
    if (!g || g.pointer !== e.pointerId) return
    release()
    if (g.on === 'ring') return
    const dx = e.clientX - g.x
    const dy = e.clientY - g.y
    const far = Math.max(Math.abs(dx), Math.abs(dy))
    if (far < TAP_PX) {
      if (e.timeStamp - g.at < TAP_MS) gesture({ kind: 'tap' })
    } else if (far > place(e).size * SWIPE) {
      const sideways = Math.abs(dx) > Math.abs(dy)
      gesture({ kind: 'swipe', value: sideways ? (dx < 0 ? 'left' : 'right') : dy < 0 ? 'up' : 'down' })
    }
  }

  return (
    // As large as the widget allows, and round: next to it, the page scrolls.
    <div className="flex grow shrink-0 basis-48 items-center justify-center [container-type:size]">
      <div
        role="application"
        tabIndex={0}
        aria-label={pluginText(part.label, i18n.language)}
        aria-describedby={hint}
        onPointerDown={down}
        onPointerMove={move}
        onPointerUp={up}
        onPointerCancel={release}
        onKeyDown={(e) => {
          const known = KEYS[e.key]
          if (!known || e.ctrlKey || e.metaKey || e.altKey) return
          e.preventDefault()
          if (known.kind === 'turn') setTurned((d) => d + known.value * NOTCH)
          gesture(known)
        }}
        className={cn(
          'relative aspect-square w-[min(100cqw,100cqh,28rem)] shrink-0 touch-none rounded-full select-none focus:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 [-webkit-touch-callout:none]',
          held === 'ring' ? 'cursor-grabbing' : 'cursor-grab',
        )}
      >
        {/* Square, unlike the disc: it must not catch a finger in the corners. */}
        <svg viewBox="-100 -100 200 200" aria-hidden className="pointer-events-none absolute inset-0 size-full">
          <circle r="100" className="fill-neutral-800" />
          <g transform={`rotate(${turned})`}>
            {/* The grip: one groove every 5 degrees, and a mark to see it turn. */}
            <circle
              r="95"
              fill="none"
              strokeWidth="10"
              pathLength="72"
              strokeDasharray="0.45 0.55"
              className={cn('transition-colors', held === 'ring' ? 'stroke-neutral-500' : 'stroke-neutral-600')}
            />
            <line y1="-86" y2="-79" strokeWidth="3" strokeLinecap="round" className="stroke-neutral-300" />
          </g>
          <circle r="76" className="fill-black stroke-neutral-900" strokeWidth="2" />
        </svg>
        <div className="absolute inset-[13%] cursor-pointer overflow-hidden rounded-full">
          <img
            src={part.src}
            alt={pluginText(part.alt, i18n.language)}
            draggable={false}
            style={{ transform: `translate(${slide.x}px, ${slide.y}px)` }}
            className={cn('size-full', held !== 'screen' && 'transition-transform motion-reduce:transition-none')}
          />
        </div>
        <span id={hint} className="sr-only">
          {t('dial.hint')}
        </span>
      </div>
    </div>
  )
}
