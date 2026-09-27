/**
 * platform/report-ui-feedback — "Debug mode", remembered on this device
 * only (never in the account). When on, the sidebar shows the Debug
 * button and recent console errors are kept for the report.
 */
import { useSyncExternalStore } from 'react'
import { installConsoleBuffer } from './consoleBuffer'

const STORAGE_KEY = 'devotion.debugMode'
const listeners = new Set<() => void>()
// Remembered for this visit when storage is blocked.
let fallback = false

export function getDebugMode(): boolean {
  try {
    return localStorage.getItem(STORAGE_KEY) === 'on'
  } catch {
    return fallback
  }
}

export function setDebugMode(on: boolean) {
  fallback = on
  try {
    if (on) localStorage.setItem(STORAGE_KEY, 'on')
    else localStorage.removeItem(STORAGE_KEY)
  } catch {
    // Not remembered, but still applied for this visit.
  }
  if (on) installConsoleBuffer()
  for (const l of listeners) l()
}

function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

export function useDebugMode(): boolean {
  return useSyncExternalStore(subscribe, getDebugMode, () => false)
}
