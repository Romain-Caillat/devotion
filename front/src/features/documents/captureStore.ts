import { useSyncExternalStore } from 'react'

/**
 * capture/photograph-documents — the one "add a document" request open
 * at a time. Every entry point (sidebar menu, phone create sheet,
 * database page button, a file dropped on the app) asks here; the
 * dialog mounted once in the shell answers.
 */
export interface CaptureRequest {
  /** A file already chosen (dropped): the dialog asks before sending it. */
  file?: File
  /** The database the person was looking at: preferred when the model hesitates. */
  databaseId?: string
}

let current: CaptureRequest | null = null
const listeners = new Set<() => void>()

function emit() {
  for (const l of listeners) l()
}

export function openDocumentCapture(request: CaptureRequest = {}): void {
  current = { ...request }
  emit()
}

export function closeDocumentCapture(): void {
  current = null
  emit()
}

function subscribe(l: () => void) {
  listeners.add(l)
  return () => {
    listeners.delete(l)
  }
}

export function useDocumentCapture(): CaptureRequest | null {
  return useSyncExternalStore(subscribe, () => current)
}

/** Marks an element whose drops file into this database. */
export const DROP_DATABASE_ATTR = 'data-document-drop-database'

/**
 * Whether a drop at `target` belongs to someone else: an editor puts a
 * dropped file in the page body, a field takes it as its value.
 */
export function dropBelongsElsewhere(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false
  return !!target.closest('[contenteditable="true"], [data-slate-editor], input, textarea, [data-no-document-drop]')
}

function hasFiles(e: DragEvent): boolean {
  return !!e.dataTransfer && Array.from(e.dataTransfer.types).includes('Files')
}

/**
 * Listens for files dropped anywhere on the app (shell only). A drop
 * inside a database page files into that database first.
 */
export function installDocumentDrop(win: Window = window): () => void {
  const over = (e: DragEvent) => {
    if (e.defaultPrevented || !hasFiles(e) || dropBelongsElsewhere(e.target)) return
    e.preventDefault()
    if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy'
  }
  const drop = (e: DragEvent) => {
    if (e.defaultPrevented || !hasFiles(e) || dropBelongsElsewhere(e.target)) return
    const file = e.dataTransfer?.files?.[0]
    if (!file) return
    e.preventDefault()
    const host = e.target instanceof Element ? e.target.closest(`[${DROP_DATABASE_ATTR}]`) : null
    openDocumentCapture({ file, databaseId: host?.getAttribute(DROP_DATABASE_ATTR) ?? undefined })
  }
  win.addEventListener('dragover', over)
  win.addEventListener('drop', drop)
  return () => {
    win.removeEventListener('dragover', over)
    win.removeEventListener('drop', drop)
  }
}
