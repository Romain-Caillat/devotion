/**
 * platform/report-ui-feedback — the sidebar's Debug button asks the
 * reporter (mounted once by the layout, so it survives the phone drawer
 * closing) to start picking.
 */
const listeners = new Set<() => void>()

export function requestDebugPick() {
  for (const l of listeners) l()
}

export function onDebugPickRequest(listener: () => void): () => void {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}
