import { afterEach } from 'vitest'
import '@testing-library/jest-dom/vitest'
// platform/work-offline — the local vault and the last-account record
// live in IndexedDB; jsdom has none.
import 'fake-indexeddb/auto'
import { i18n, initI18n } from './i18n'

// platform/translate-the-interface — tests run in English (the text
// existing tests query by); a test that checks French switches to it
// and is put back afterwards.
await initI18n('en')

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

// Polyfill IntersectionObserver for jsdom (required by @ariakit/react)
if (typeof globalThis.IntersectionObserver === 'undefined') {
  globalThis.IntersectionObserver = class IntersectionObserver {
    observe() {}
    unobserve() {}
    disconnect() {}
  } as unknown as typeof IntersectionObserver
}

// Polyfill CSS.supports for jsdom (required by @ariakit/react)
if (typeof CSS !== 'undefined' && typeof CSS.supports !== 'function') {
  Object.defineProperty(CSS, 'supports', { value: () => false, configurable: true })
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
  if (i18n.language !== 'en') await i18n.changeLanguage('en')
  try {
    localStorage.clear()
  } catch {
    // storage unavailable in this environment
  }
})
