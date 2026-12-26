import { useId, useState } from 'react'
import { useTranslation } from 'react-i18next'
import {
  ArrowDown,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  Download,
  Pointer,
  RotateCcw,
  RotateCw,
  type LucideIcon,
} from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import { pluginText, type PluginIcon, type PluginPart, type PluginText } from '@/lib/plugins'
import { cn } from '@/lib/utils'
import { PluginDial } from './PluginDial'

export type RunAction = (action: string, key: string | null, value: unknown) => Promise<void>

const ICONS: Record<PluginIcon, LucideIcon> = {
  'rotate-left': RotateCcw,
  'rotate-right': RotateCw,
  tap: Pointer,
  left: ArrowLeft,
  right: ArrowRight,
  up: ArrowUp,
  down: ArrowDown,
  download: Download,
}

const TONES = {
  good: 'bg-green-500',
  bad: 'bg-destructive',
  neutral: 'bg-amber-500',
  off: 'bg-muted-foreground/40',
}

type Of<T extends PluginPart['type']> = Extract<PluginPart, { type: T }>

function useText() {
  const { i18n } = useTranslation()
  return (value: PluginText) => pluginText(value, i18n.language)
}

/** The parts of a panel, drawn with Devotion's own components. */
export function PluginParts({ parts, run }: { parts: PluginPart[]; run: RunAction }) {
  // A part has no id. Its place and binding name it well enough: a
  // control keeps its focus while the values around it move.
  return parts.map((part, i) => (
    <Part key={`${i}:${part.type}:${'key' in part ? part.key : ''}`} part={part} run={run} />
  ))
}

function Part({ part, run }: { part: PluginPart; run: RunAction }) {
  const say = useText()
  switch (part.type) {
    case 'status':
      return (
        <p className="flex items-center gap-2 text-sm font-medium" role="status">
          <span className={cn('size-2 shrink-0 rounded-full', TONES[part.tone])} aria-hidden />
          {say(part.text)}
        </p>
      )
    case 'image':
      return <img src={part.src} alt={say(part.alt)} className="mx-auto min-h-0 w-full max-w-56 shrink-0" />
    case 'stats':
      return (
        <dl className="grid grid-cols-[1fr_auto] gap-x-3 gap-y-1 text-sm">
          {part.items.map((s, i) => (
            <div key={i} className="contents">
              <dt className="text-muted-foreground">{say(s.label)}</dt>
              <dd className="text-right font-medium tabular-nums">{s.value}</dd>
            </div>
          ))}
        </dl>
      )
    case 'log':
      return (
        <details className="text-sm">
          <summary className="cursor-pointer text-muted-foreground">{say(part.label)}</summary>
          <pre className="mt-1 max-h-48 overflow-auto rounded bg-muted p-2 text-xs whitespace-pre-wrap">
            {[...part.lines].reverse().join('\n')}
          </pre>
        </details>
      )
    case 'section':
      return (
        <details className="rounded-md border border-border px-3 py-2">
          <summary className="cursor-pointer text-sm font-medium">{say(part.title)}</summary>
          <div className="mt-3 flex flex-col gap-3">
            <PluginParts parts={part.items} run={run} />
          </div>
        </details>
      )
    case 'buttons':
      return <Buttons part={part} run={run} />
    case 'dial':
      return <PluginDial part={part} run={run} />
    case 'slider':
      return <Slider key={part.value} part={part} run={run} />
    case 'toggle':
      return <Toggle key={String(part.value)} part={part} run={run} />
    case 'color':
      return <Color key={part.value} part={part} run={run} />
    case 'text':
      return <TextField key={part.value} part={part} run={run} />
    case 'select':
      return <Select key={part.value} part={part} run={run} />
    case 'order':
      return <Order part={part} run={run} />
  }
}

function Buttons({ part, run }: { part: Of<'buttons'>; run: RunAction }) {
  const say = useText()
  return (
    <div className="flex flex-wrap justify-center gap-2">
      {part.items.map((b, i) => {
        const Icon = b.icon && ICONS[b.icon]
        const label = say(b.label)
        // Alone, a button says what it does; in a row, its icon is enough.
        const iconOnly = Icon && part.items.length > 1
        return (
          <Button
            key={i}
            variant="outline"
            size="sm"
            aria-label={label}
            title={label}
            onClick={() => void run(part.action, part.key, b.value)}
          >
            {Icon && <Icon size={16} aria-hidden />}
            {!iconOnly && label}
          </Button>
        )
      })}
    </div>
  )
}

/** Label on the left, control on the right. */
function Row({ id, label, children }: { id: string; label: string; children: React.ReactNode }) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 text-sm">
      <label htmlFor={id}>{label}</label>
      {children}
    </div>
  )
}

// Each control below shows what was just chosen without waiting. The
// plugin's answer remounts it with the value it kept (`key`), and a
// refusal remounts the whole panel.

function Slider({ part, run }: { part: Of<'slider'>; run: RunAction }) {
  const say = useText()
  const id = useId()
  const [value, setValue] = useState(part.value)
  const send = () => {
    if (value !== part.value) void run(part.action, part.key, value)
  }
  return (
    <div className="flex flex-col gap-1 text-sm">
      <div className="flex justify-between gap-3">
        <label htmlFor={id}>{say(part.label)}</label>
        <span className="tabular-nums text-muted-foreground">{value}</span>
      </div>
      <input
        id={id}
        type="range"
        min={part.min}
        max={part.max}
        value={value}
        onChange={(e) => setValue(Number(e.target.value))}
        // Once let go, not at every step on the way.
        onPointerUp={send}
        onKeyUp={send}
        onBlur={send}
        className="w-full accent-primary"
      />
    </div>
  )
}

function Toggle({ part, run }: { part: Of<'toggle'>; run: RunAction }) {
  const say = useText()
  const id = useId()
  const [on, setOn] = useState(part.value)
  return (
    <Row id={id} label={say(part.label)}>
      <Checkbox
        id={id}
        checked={on}
        onCheckedChange={(next) => {
          setOn(next)
          void run(part.action, part.key, next)
        }}
      />
    </Row>
  )
}

function Color({ part, run }: { part: Of<'color'>; run: RunAction }) {
  const say = useText()
  const id = useId()
  const [value, setValue] = useState(part.value)
  return (
    <Row id={id} label={say(part.label)}>
      <input
        id={id}
        type="color"
        value={value}
        onChange={(e) => setValue(e.target.value)}
        // Once the picker is closed: it reports every shade on the way.
        onBlur={() => value !== part.value && void run(part.action, part.key, value)}
        className="h-7 w-12 cursor-pointer rounded border border-input bg-transparent"
      />
    </Row>
  )
}

function TextField({ part, run }: { part: Of<'text'>; run: RunAction }) {
  const say = useText()
  const id = useId()
  const [value, setValue] = useState(part.value)
  const send = () => {
    if (value.trim() !== part.value) void run(part.action, part.key, value.trim())
  }
  return (
    <Row id={id} label={say(part.label)}>
      <Input
        id={id}
        value={value}
        onChange={(e) => setValue(e.target.value)}
        onBlur={send}
        onKeyDown={(e) => {
          if (e.key === 'Enter') e.currentTarget.blur()
        }}
        className="h-8 w-40"
        maxLength={200}
        autoComplete="off"
      />
    </Row>
  )
}

function Select({ part, run }: { part: Of<'select'>; run: RunAction }) {
  const say = useText()
  const id = useId()
  const [value, setValue] = useState(part.value)
  return (
    <Row id={id} label={say(part.label)}>
      <select
        id={id}
        value={value}
        onChange={(e) => {
          setValue(e.target.value)
          void run(part.action, part.key, e.target.value)
        }}
        className="rounded border border-input bg-background px-2 py-1 focus:outline-none focus:ring-1 focus:ring-ring"
      >
        {part.options.map((o) => (
          <option key={o.value} value={o.value}>
            {say(o.label)}
          </option>
        ))}
      </select>
    </Row>
  )
}

function Order({ part, run }: { part: Of<'order'>; run: RunAction }) {
  const { t } = useTranslation('plugins')
  const say = useText()
  const send = (items: Of<'order'>['items']) =>
    void run(
      part.action,
      part.key,
      items.map(({ id, on }) => ({ id, on })),
    )
  const move = (from: number, to: number) => {
    const items = [...part.items]
    items.splice(to, 0, ...items.splice(from, 1))
    send(items)
  }
  return (
    <fieldset className="flex flex-col gap-1 text-sm">
      <legend className="mb-1 font-medium">{say(part.label)}</legend>
      <ul className="flex flex-col gap-1">
        {part.items.map((item, i) => {
          const name = say(item.label)
          return (
            <li key={item.id} className="flex items-center gap-2">
              <label className="flex flex-1 items-center gap-2">
                <Checkbox
                  checked={item.on}
                  onCheckedChange={(on) => send(part.items.map((x) => (x.id === item.id ? { ...x, on } : x)))}
                />
                {name}
              </label>
              <Button
                variant="ghost"
                size="icon-sm"
                disabled={i === 0}
                aria-label={t('order.up', { name })}
                onClick={() => move(i, i - 1)}
              >
                <ArrowUp size={14} aria-hidden />
              </Button>
              <Button
                variant="ghost"
                size="icon-sm"
                disabled={i === part.items.length - 1}
                aria-label={t('order.down', { name })}
                onClick={() => move(i, i + 1)}
              >
                <ArrowDown size={14} aria-hidden />
              </Button>
            </li>
          )
        })}
      </ul>
    </fieldset>
  )
}
