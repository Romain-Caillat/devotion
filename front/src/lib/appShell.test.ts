import { describe, it, expect } from 'vitest'
import { shouldRegisterAppShell } from './appShell'

function fakeWindow(extra: Record<string, unknown> = {}): Window {
  return { navigator: { serviceWorker: {} }, ...extra } as unknown as Window
}

describe('app shell registration (platform/work-offline)', () => {
  it('registers on the web build', () => {
    expect(shouldRegisterAppShell(true, fakeWindow())).toBe(true)
  })

  it('never in the dev server', () => {
    expect(shouldRegisterAppShell(false, fakeWindow())).toBe(false)
  })

  it('never inside the installed app', () => {
    expect(shouldRegisterAppShell(true, fakeWindow({ __TAURI_INTERNALS__: {} }))).toBe(false)
  })

  it('not where the browser has no service workers', () => {
    expect(shouldRegisterAppShell(true, { navigator: {} } as unknown as Window)).toBe(false)
  })
})
