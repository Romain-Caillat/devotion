import { afterEach } from 'vitest'
import '@testing-library/jest-dom/vitest'

// Polyfill ResizeObserver for jsdom (required by cmdk)
if (typeof globalThis.ResizeObserver === 'undefined') {
  globalThis.ResizeObserver = class ResizeObserver {
    observe() {}
    unobserve() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver
}

// Polyfill scrollIntoView for jsdom (required by cmdk)
if (typeof Element.prototype.scrollIntoView === 'undefined') {
  Element.prototype.scrollIntoView = function () {}
}

// Recent Node versions expose their own `localStorage` global, which
// is undefined without `--localstorage-file` and hides jsdom's. Give
// tests a plain in-memory Storage instead.
if (typeof globalThis.localStorage?.getItem !== 'function') {
  const data = new Map<string, string>()
  const memoryStorage: Storage = {
    get length() {
      return data.size
    },
    clear: () => data.clear(),
    getItem: (k) => data.get(k) ?? null,
    key: (i) => [...data.keys()][i] ?? null,
    removeItem: (k) => void data.delete(k),
    setItem: (k, v) => void data.set(k, String(v)),
  }
  Object.defineProperty(globalThis, 'localStorage', { value: memoryStorage, configurable: true })
}

// The save queue keeps module-level state (timers, pending edits);
// reset it so one test's unsaved edit never leaks into the next.
// Imported lazily so it binds to each file's mocked `@/lib/api`.
afterEach(async () => {
  const { resetSaveQueueForTests } = await import('./lib/saveQueue')
  resetSaveQueueForTests()
  try {
    localStorage.clear()
  } catch {
    // storage unavailable in this environment
  }
})
