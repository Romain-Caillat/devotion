import { useEffect, useState } from 'react'
import { createPortal } from 'react-dom'
import { useTranslation } from 'react-i18next'
import { DEBUG_UI_ATTR } from './describeElement'

/** The debug UI (card, hint, outlines) is never picked nor blocked. */
function isDebugUi(target: EventTarget | null): boolean {
  return target instanceof Element && target.closest(`[${DEBUG_UI_ATTR}]`) !== null
}

function pickable(target: EventTarget | null): Element | null {
  if (!(target instanceof Element) || isDebugUi(target)) return null
  const doc = target.ownerDocument
  if (target === doc.documentElement || target === doc.body) return null
  return target
}

/**
 * Pick mode: the element under the pointer is outlined, a click picks
 * it, Esc cancels. Events are caught on `window` in the capture phase,
 * before the app sees them, so nothing in the app is pressed, dragged
 * or opened meanwhile (down events included: drag grips and long-press
 * menus act on them).
 */
export function DebugPicker({
  onPick,
  onCancel,
}: {
  onPick: (el: Element) => void
  onCancel: () => void
}) {
  const { t } = useTranslation('debug')
  const [hovered, setHovered] = useState<{ el: Element; rect: DOMRect } | null>(null)

  useEffect(() => {
    const block = (e: Event) => {
      if (isDebugUi(e.target)) return
      e.preventDefault()
      e.stopPropagation()
      e.stopImmediatePropagation()
    }
    const move = (e: Event) => {
      const el = pickable(e.target)
      setHovered(el ? { el, rect: el.getBoundingClientRect() } : null)
    }
    const click = (e: MouseEvent) => {
      if (isDebugUi(e.target)) return
      block(e)
      const el = pickable(e.target)
      if (el) onPick(el)
    }
    const key = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return
      block(e)
      onCancel()
    }
    // Touch: stopped but not cancelled, or the browser never sends the
    // click that picks.
    const touch = (e: Event) => {
      if (!isDebugUi(e.target)) e.stopImmediatePropagation()
    }
    const blocked = ['pointerdown', 'pointerup', 'mousedown', 'mouseup', 'dblclick', 'contextmenu', 'auxclick']
    for (const type of blocked) window.addEventListener(type, block, true)
    window.addEventListener('touchstart', touch, true)
    window.addEventListener('pointermove', move, true)
    window.addEventListener('mouseover', move, true)
    window.addEventListener('click', click, true)
    window.addEventListener('keydown', key, true)
    const root = document.documentElement
    const previousCursor = root.style.cursor
    root.style.cursor = 'crosshair'
    return () => {
      for (const type of blocked) window.removeEventListener(type, block, true)
      window.removeEventListener('touchstart', touch, true)
      window.removeEventListener('pointermove', move, true)
      window.removeEventListener('mouseover', move, true)
      window.removeEventListener('click', click, true)
      window.removeEventListener('keydown', key, true)
      root.style.cursor = previousCursor
    }
  }, [onPick, onCancel])

  return createPortal(
    <div {...{ [DEBUG_UI_ATTR]: '' }}>
      {hovered && (
        <div
          aria-hidden
          data-testid="debug-hover-outline"
          className="pointer-events-none fixed z-[2147483646] rounded-sm border-2 border-sky-500 bg-sky-500/10"
          style={{
            left: hovered.rect.left,
            top: hovered.rect.top,
            width: hovered.rect.width,
            height: hovered.rect.height,
          }}
        >
          <span className="absolute -top-5 left-0 whitespace-nowrap rounded bg-sky-600 px-1 font-mono text-[10px] leading-4 text-white">
            {hovered.el.tagName.toLowerCase()}
          </span>
        </div>
      )}
      <div
        role="status"
        className="pointer-events-none fixed left-1/2 top-3 z-[2147483647] -translate-x-1/2 rounded-md bg-foreground px-3 py-1.5 text-xs text-background shadow-lg"
      >
        {t('picker.hint')}
      </div>
    </div>,
    document.body,
  )
}
