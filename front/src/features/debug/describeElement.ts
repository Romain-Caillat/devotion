/**
 * platform/report-ui-feedback — what a debug report says about one
 * element of the screen, so a development agent finds it again.
 */
export interface ElementRect {
  x: number
  y: number
  width: number
  height: number
}

export interface ElementInfo {
  tag: string
  id?: string
  classes: string[]
  text: string
  /** A CSS selector that finds this element again. */
  path: string
  /**
   * Nearest React components, innermost first. A production build only
   * knows those with a `displayName`.
   */
  components: string[]
  rect: ElementRect
  /** `outerHTML`, truncated. */
  html: string
}

export const MAX_HTML = 2000
const MAX_TEXT = 200
const MAX_COMPONENTS = 5

/** Marks the debug UI itself, which is never picked. */
export const DEBUG_UI_ATTR = 'data-debug-ui'

function escapeIdent(value: string): string {
  if (typeof CSS !== 'undefined' && typeof CSS.escape === 'function') return CSS.escape(value)
  return value.replace(/^(\d)/, '\\3$1 ').replace(/([^\w-])/g, '\\$1')
}

function hasUniqueId(el: Element): boolean {
  if (!el.id) return false
  try {
    return el.ownerDocument.querySelectorAll(`#${escapeIdent(el.id)}`).length === 1
  } catch {
    return false
  }
}

/** `div#root > main > ul > li:nth-of-type(3) > button`. */
export function cssPath(el: Element): string {
  const parts: string[] = []
  let node: Element | null = el
  while (node && node !== node.ownerDocument.documentElement) {
    const tag = node.tagName.toLowerCase()
    if (hasUniqueId(node)) {
      parts.unshift(`${tag}#${escapeIdent(node.id)}`)
      break
    }
    const parent: Element | null = node.parentElement
    let part = tag
    if (parent) {
      const same = Array.from(parent.children).filter((c) => c.tagName === node!.tagName)
      if (same.length > 1) part += `:nth-of-type(${same.indexOf(node) + 1})`
    }
    parts.unshift(part)
    node = parent
  }
  return parts.join(' > ')
}

type Fiber = { type: unknown; return: Fiber | null }
type Named = { displayName?: string; name?: string }

/**
 * A production build minifies function names into noise (`Jr`), so there
 * only `displayName` counts: the build sets it on the app's own
 * components (`front/build-plugins/componentNames.ts`), and some
 * libraries set their own.
 */
function nameOf(x: Named, dev: boolean): string | null {
  return x.displayName || (dev ? x.name : undefined) || null
}

function componentName(type: unknown, dev: boolean): string | null {
  if (!type || typeof type === 'string') return null
  const t = type as Named & { render?: Named; type?: unknown }
  if (typeof type === 'function') return nameOf(t, dev)
  if (typeof type === 'object') {
    if (t.displayName) return t.displayName
    if (t.render) return nameOf(t.render, dev)
    if (t.type) return componentName(t.type, dev)
  }
  return null
}

/** Names of the React components around `el`, innermost first. */
export function reactComponents(el: Element, dev: boolean = import.meta.env.DEV): string[] {
  let node: Element | null = el
  let fiber: Fiber | null = null
  while (node && !fiber) {
    const key = Object.keys(node).find((k) => k.startsWith('__reactFiber$'))
    fiber = key ? ((node as unknown as Record<string, Fiber>)[key] ?? null) : null
    node = node.parentElement
  }
  const names: string[] = []
  for (let f = fiber; f && names.length < MAX_COMPONENTS; f = f.return) {
    const name = componentName(f.type, dev)
    if (name && names[names.length - 1] !== name) names.push(name)
  }
  return names
}

function clip(value: string, max: number): string {
  return value.length > max ? `${value.slice(0, max)}…` : value
}

export function describeElement(el: Element): ElementInfo {
  const r = el.getBoundingClientRect()
  const raw = (el as HTMLElement).innerText ?? el.textContent ?? ''
  return {
    tag: el.tagName.toLowerCase(),
    ...(el.id ? { id: el.id } : {}),
    classes: Array.from(el.classList),
    text: clip(raw.replace(/\s+/g, ' ').trim(), MAX_TEXT),
    path: cssPath(el),
    components: reactComponents(el),
    rect: {
      x: Math.round(r.x),
      y: Math.round(r.y),
      width: Math.round(r.width),
      height: Math.round(r.height),
    },
    html: clip(el.outerHTML, MAX_HTML),
  }
}

/** A short name for the card: `button#save.primary`. */
export function shortLabel(info: Pick<ElementInfo, 'tag' | 'id' | 'classes'>): string {
  const id = info.id ? `#${info.id}` : ''
  const cls = info.classes.slice(0, 2).map((c) => `.${c}`).join('')
  return `${info.tag}${id}${cls}`
}
