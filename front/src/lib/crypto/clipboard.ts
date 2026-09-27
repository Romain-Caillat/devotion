/**
 * access/enforce-encryption-tiers — "Copy without showing": the value
 * goes to the clipboard and is cleared 60 seconds later. When the page
 * may read the clipboard, it clears only if the value is still there
 * (something copied since is left alone); when it may not, it clears
 * anyway: an extra empty clipboard is cheaper than a secret left in it.
 */
export const CLIPBOARD_CLEAR_MS = 60_000

export interface ClipboardLike {
  writeText(text: string): Promise<void>
  readText?(): Promise<string>
}

/** Copy `text`; returns a function that clears now (and cancels the timer). */
export async function copySecret(
  text: string,
  opts: { clearAfterMs?: number; clipboard?: ClipboardLike } = {},
): Promise<() => Promise<void>> {
  const clipboard = opts.clipboard ?? navigator.clipboard
  await clipboard.writeText(text)
  let done = false
  const clear = async () => {
    if (done) return
    done = true
    clearTimeout(timer)
    let still = true
    if (typeof clipboard.readText === 'function') {
      try {
        still = (await clipboard.readText()) === text
      } catch {
        still = true
      }
    }
    if (still) {
      try {
        await clipboard.writeText('')
      } catch {
        // The page lost focus: nothing more it can do.
      }
    }
  }
  const timer = setTimeout(() => void clear(), opts.clearAfterMs ?? CLIPBOARD_CLEAR_MS)
  return clear
}
