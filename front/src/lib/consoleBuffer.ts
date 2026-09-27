/**
 * platform/report-ui-feedback — the last console errors and warnings,
 * attached to a debug report. Installed only while debug mode is on
 * (at startup, or when it is turned on); the originals are always
 * called through.
 */
export interface ConsoleEntry {
  level: 'error' | 'warn'
  message: string
  at: string
}

export const CONSOLE_BUFFER_SIZE = 20
const MAX_MESSAGE = 2000

let entries: ConsoleEntry[] = []
let originals: { error: typeof console.error; warn: typeof console.warn } | null = null

function describe(arg: unknown): string {
  if (arg instanceof Error) {
    const stack = arg.stack?.split('\n').slice(1, 4).join('\n')
    return stack ? `${arg.name}: ${arg.message}\n${stack}` : `${arg.name}: ${arg.message}`
  }
  if (typeof arg === 'string') return arg
  try {
    return JSON.stringify(arg) ?? String(arg)
  } catch {
    return String(arg)
  }
}

function push(level: ConsoleEntry['level'], args: unknown[]) {
  let message = args.map(describe).join(' ')
  if (message.length > MAX_MESSAGE) message = `${message.slice(0, MAX_MESSAGE)}…`
  entries.push({ level, message, at: new Date().toISOString() })
  if (entries.length > CONSOLE_BUFFER_SIZE) entries = entries.slice(-CONSOLE_BUFFER_SIZE)
}

export function installConsoleBuffer() {
  if (originals) return
  const saved = { error: console.error, warn: console.warn }
  originals = saved
  console.error = (...args: unknown[]) => {
    push('error', args)
    saved.error.apply(console, args)
  }
  console.warn = (...args: unknown[]) => {
    push('warn', args)
    saved.warn.apply(console, args)
  }
}

/** Tests: put the console back and forget what was kept. */
export function uninstallConsoleBuffer() {
  if (originals) {
    console.error = originals.error
    console.warn = originals.warn
    originals = null
  }
  entries = []
}

export function getConsoleEntries(): ConsoleEntry[] {
  return [...entries]
}
