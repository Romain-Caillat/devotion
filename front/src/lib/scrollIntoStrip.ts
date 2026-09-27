/**
 * Bring `item` fully into view inside the horizontal strip `strip` by
 * moving the strip's own `scrollLeft` only. Unlike `scrollIntoView`,
 * this never scrolls an ancestor (the page, a snap-scrolling board)
 * and never moves focus. No-op when the item is already visible.
 */
export function scrollIntoStrip(strip: HTMLElement, item: HTMLElement): void {
  const stripRect = strip.getBoundingClientRect()
  const itemRect = item.getBoundingClientRect()
  const left = itemRect.left - stripRect.left + strip.scrollLeft
  const right = left + itemRect.width
  if (left < strip.scrollLeft) {
    strip.scrollLeft = left
  } else if (right > strip.scrollLeft + strip.clientWidth) {
    strip.scrollLeft = right - strip.clientWidth
  }
}
