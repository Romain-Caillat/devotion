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

const NOTCH = 15 // degrees, for a ring without a level
const SWEEP = 270 // degrees from 0 to full, open at the bottom
const SETTLE_MS = 700 // for the plugin to tell the new level, once let go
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

/** `at`: where the ring is; `sent`: the level the messages so far add up to. */
interface Scale {
  at: number
  sent: number
  step: number
}

type Grip =
  | { on: 'ring'; pointer: number; angle: number; rest: number; scale: Scale | null }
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
  const gesture = (gesture: Gesture) => {
    const last = waiting.current.at(-1)
    if (gesture.kind === 'turn' && last?.kind === 'turn') {
      const value = Math.max(-MAX_TURN, Math.min(MAX_TURN, last.value + gesture.value))
      waiting.current[waiting.current.length - 1] = { kind: 'turn', value }
    } else {
      waiting.current.push(gesture)
    }
    void flush()
  }
  return { gesture, busy }
}

const fraction = (v: number) => Math.max(0, Math.min(1, v))
const toDegrees = (level: number) => (level - 0.5) * SWEEP

/** Notches to send for the ring's new place. Pushed to an end, it goes all
 *  the way there, whatever part of a notch is left. Elsewhere it takes the
 *  nearest one, a little late: held between two, it does not flicker. */
function notchesTo(scale: Scale): number {
  const steps = (scale.at - scale.sent) / scale.step
  const whole = scale.at === 0 || scale.at === 1 ? Math.ceil(Math.abs(steps) - 1e-6) : Math.floor(Math.abs(steps) + 0.4)
  return whole === 0 ? 0 : Math.sign(steps) * whole
}

/** A round screen in a ring that turns: handled like the real thing, with a
 *  finger, a mouse or the keyboard. Held, the ring follows the finger; let go,
 *  it points at the level the plugin tells, in line with the screen's arc. */
export function PluginDial({ part, run }: { part: Extract<PluginPart, { type: 'dial' }>; run: RunAction }) {
  const { t, i18n } = useTranslation('plugins')
  const hint = useId()
  const grip = useRef<Grip | null>(null)
  const [held, setHeld] = useState(false)
  const [turned, setTurned] = useState(0)
  /** The ring is where the plugin says, not where a finger just put it. */
  const [follows, setFollows] = useState(true)
  const settling = useRef<number | undefined>(undefined)
  useEffect(() => () => window.clearTimeout(settling.current), [])
  const { gesture, busy } = useGestures((value) => run(part.action, part.key, value))

  // Without a level the ring stays where it was left.
  if (follows && part.scale && turned !== toDegrees(part.scale.level)) setTurned(toDegrees(part.scale.level))

  const settle = () => {
    window.clearTimeout(settling.current)
    settling.current = window.setTimeout(() => {
      if (busy.current) settle()
      else if (grip.current?.on !== 'ring') setFollows(true)
    }, SETTLE_MS)
  }
  const spin = (by: number) => setTurned((d) => ((d + by + 540) % 360) - 180)

  const release = () => {
    if (grip.current?.on === 'ring') settle()
    grip.current = null
    setHeld(false)
  }

  const down = (e: React.PointerEvent<HTMLElement>) => {
    if (grip.current || e.button !== 0) return
    const { far, angle } = place(e)
    e.currentTarget.setPointerCapture?.(e.pointerId)
    grip.current =
      far > SCREEN
        ? {
            on: 'ring',
            pointer: e.pointerId,
            angle,
            rest: 0,
            // Caught again before it settled, it goes on from where it is.
            scale: part.scale && {
              at: fraction(follows ? part.scale.level : turned / SWEEP + 0.5),
              sent: fraction(follows ? part.scale.level : turned / SWEEP + 0.5),
              step: part.scale.step,
            },
          }
        : { on: 'screen', pointer: e.pointerId, x: e.clientX, y: e.clientY, at: e.timeStamp }
    if (grip.current.on === 'screen') return
    setHeld(true)
    setFollows(false)
  }

  const move = (e: React.PointerEvent<HTMLElement>) => {
    const g = grip.current
    if (g?.on !== 'ring' || g.pointer !== e.pointerId) return
    const { angle } = place(e)
    // The short way round, also across the left side where the angle jumps.
    const by = ((angle - g.angle + 540) % 360) - 180
    g.angle = angle
    let notches: number
    if (g.scale) {
      g.scale.at = fraction(g.scale.at + by / SWEEP)
      setTurned(toDegrees(g.scale.at))
      notches = notchesTo(g.scale)
      g.scale.sent = fraction(g.scale.sent + notches * g.scale.step)
    } else {
      g.rest += by
      spin(by)
      notches = Math.trunc(g.rest / NOTCH)
      g.rest -= notches * NOTCH
    }
    if (notches === 0) return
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
          // With a level, the ring moves when the plugin tells the new one.
          if (known.kind === 'turn' && !part.scale) spin(known.value * NOTCH)
          gesture(known)
        }}
        className={cn(
          'relative aspect-square w-[min(100cqw,100cqh,28rem)] shrink-0 touch-none rounded-full select-none focus:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 [-webkit-touch-callout:none]',
          held ? 'cursor-grabbing' : 'cursor-grab',
        )}
      >
        {/* Square, unlike the disc: it must not catch a finger in the corners. */}
        <svg viewBox="-100 -100 200 200" aria-hidden className="pointer-events-none absolute inset-0 size-full">
          <circle r="100" className="fill-neutral-800" />
          <g
            style={{ transform: `rotate(${turned}deg)` }}
            className={cn(follows && 'transition-transform duration-200 motion-reduce:transition-none')}
          >
            {/* The grip: one groove every 5 degrees, and a mark that points at the level. */}
            <circle
              r="95"
              fill="none"
              strokeWidth="10"
              pathLength="72"
              strokeDasharray="0.45 0.55"
              className={cn('transition-colors', held ? 'stroke-neutral-500' : 'stroke-neutral-600')}
            />
            <line y1="-86" y2="-79" strokeWidth="3" strokeLinecap="round" className="stroke-neutral-300" />
          </g>
          <circle r="76" className="fill-black stroke-neutral-900" strokeWidth="2" />
        </svg>
        <div className="absolute inset-[13%] cursor-pointer overflow-hidden rounded-full">
          <img src={part.src} alt={pluginText(part.alt, i18n.language)} draggable={false} className="size-full" />
        </div>
        <span id={hint} className="sr-only">
          {t('dial.hint')}
        </span>
      </div>
    </div>
  )
}
