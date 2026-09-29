import { useCallback, useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { i18n } from '@/i18n'
import { sendDebugReport, type DebugReportPayload } from '@/lib/api'
import { getConsoleEntries } from '@/lib/consoleBuffer'
import { useDebugMode } from '@/lib/debugMode'
import { apiErrorMessage } from '@/lib/errorMessages'
import { onDebugPickRequest } from './debugBus'
import { DebugPicker } from './DebugPicker'
import { DebugReportCard, type PickedElement } from './DebugReportCard'
import { describeElement } from './describeElement'

export const MAX_PICKED = 10
const PAGE_ROUTE = /^\/(?:page|database|dashboard|view)\/([0-9a-f-]{36})(?:[/?#]|$)/i

/** A `<meta>` the build puts in index.html (front/build-plugins/buildInfo.ts). */
function buildMeta(name: 'devotion-version' | 'devotion-commit'): string | undefined {
  return document.querySelector<HTMLMetaElement>(`meta[name="${name}"]`)?.content || undefined
}

/** What the browser can tell about where the report was made. */
export function reportContext(): DebugReportPayload['context'] {
  const { href, pathname, search, hash } = window.location
  const pageId = PAGE_ROUTE.exec(pathname)?.[1]
  const appVersion = buildMeta('devotion-version')
  const commit = buildMeta('devotion-commit')
  return {
    url: href,
    route: `${pathname}${search}${hash}`,
    ...(pageId ? { pageId } : {}),
    viewport: {
      width: window.innerWidth,
      height: window.innerHeight,
      devicePixelRatio: window.devicePixelRatio || 1,
    },
    userAgent: navigator.userAgent,
    ...(appVersion ? { appVersion } : {}),
    ...(commit ? { commit } : {}),
    theme: document.documentElement.classList.contains('dark') ? 'dark' : 'light',
    language: i18n.resolvedLanguage ?? i18n.language,
    console: getConsoleEntries(),
  }
}

/**
 * platform/report-ui-feedback — pick elements of the screen and send a
 * report about them. Mounted once by the layout; does nothing unless
 * debug mode is on. The sidebar's Debug button starts it.
 */
export function DebugReporter() {
  const enabled = useDebugMode()
  const { t } = useTranslation('debug')
  const [picking, setPicking] = useState(false)
  const [picked, setPicked] = useState<PickedElement[]>([])
  const [sending, setSending] = useState(false)
  const nextKey = useRef(1)

  const reset = useCallback(() => {
    setPicking(false)
    setPicked([])
  }, [])

  useEffect(() => {
    if (!enabled) {
      reset()
      return
    }
    return onDebugPickRequest(() => setPicking(true))
  }, [enabled, reset])

  const handlePick = useCallback((el: Element) => {
    setPicking(false)
    setPicked((list) => {
      if (list.some((p) => p.el === el) || list.length >= MAX_PICKED) return list
      return [...list, { key: nextKey.current++, el, info: describeElement(el) }]
    })
  }, [])
  const handleCancelPick = useCallback(() => setPicking(false), [])

  const handleSend = async (prompt: string) => {
    setSending(true)
    try {
      await sendDebugReport({ prompt, elements: picked.map((p) => p.info), context: reportContext() })
      toast.success(t('card.sent'))
      reset()
    } catch (err) {
      toast.error(apiErrorMessage(err, 'debug') ?? t('card.failed'))
    } finally {
      setSending(false)
    }
  }

  if (!enabled) return null
  return (
    <>
      {picking && <DebugPicker onPick={handlePick} onCancel={handleCancelPick} />}
      {picked.length > 0 && (
        <DebugReportCard
          picked={picked}
          picking={picking}
          sending={sending}
          consoleCount={getConsoleEntries().length}
          onAdd={() => setPicking(true)}
          onRemove={(key) => setPicked((list) => list.filter((p) => p.key !== key))}
          onSend={handleSend}
          onCancel={reset}
        />
      )}
    </>
  )
}
