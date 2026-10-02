import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { getInlineImages, getRemoteImage, REMOTE_IMAGE_PREFIX, type Mail } from '@/lib/mail'

/**
 * capture/read-mails-as-sent — a mail's layout, in a sealed frame.
 *
 * The walls, in order:
 * 1. the server cleaned the HTML (no script, handler, form, frame; CSS
 *    that can fetch nothing; no image address at all);
 * 2. the frame is sandboxed **without `allow-scripts`**: nothing in it can
 *    run. `allow-same-origin` lets this screen measure its height and
 *    place the images; it is safe only because scripts are off — never
 *    add `allow-scripts` next to it;
 * 3. its own policy forbids every fetch but images this screen hands it
 *    (`blob:`), forms and a `<base>` change.
 *
 * Images: an embedded one is read from the mailbox (one call per mail);
 * a remote one only when `showRemote`, fetched by the server. Each is
 * placed as a `blob:` address on its `img[data-cid]`.
 */

const POLICY =
  "default-src 'none'; img-src blob:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"

const BASE_STYLE = `
html, body { margin: 0; padding: 0; background: #fff; color: #111; }
html { overflow: hidden; }
body { transform-origin: 0 0; }
body { padding: 16px; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
  font-size: 14px; line-height: 1.5; overflow-wrap: break-word; }
img[data-cid]:not([src]) { background: #f1f1f1; }
`

/** The frame's document: the cleaned layout, every image address moved
 *  to `data-cid` so nothing loads before this screen places it. */
export function buildFrameDocument(html: string): string {
  const doc = new DOMParser().parseFromString(html, 'text/html')
  for (const img of Array.from(doc.querySelectorAll('img'))) {
    const src = img.getAttribute('src') ?? ''
    img.removeAttribute('src')
    img.removeAttribute('srcset')
    if (src.toLowerCase().startsWith('cid:')) img.setAttribute('data-cid', src.slice(4).toLowerCase())
  }
  const meta = doc.createElement('meta')
  meta.setAttribute('http-equiv', 'Content-Security-Policy')
  meta.setAttribute('content', POLICY)
  const base = doc.createElement('base')
  base.setAttribute('target', '_blank')
  const style = doc.createElement('style')
  style.textContent = BASE_STYLE
  doc.head.prepend(meta, base, style)
  return `<!doctype html>${doc.documentElement.outerHTML}`
}

/**
 * Scale the frame's content down when it is wider than the frame; the
 * height the frame needs. A transform, not `zoom`: layout sizes
 * (`scrollWidth`, `scrollHeight`) then ignore the scale in every engine,
 * so the height is exactly the content's height times the scale.
 */
function fitToWidth(el: HTMLIFrameElement, doc: Document): number {
  const body = doc.body
  body.style.transform = ''
  const width = el.clientWidth
  const wide = body.scrollWidth
  const scale = width > 0 && wide > width + 1 ? width / wide : 1
  if (scale < 1) body.style.transform = `scale(${scale})`
  return Math.ceil(body.scrollHeight * scale) + 2
}

function base64ToBlob(data: string, mime: string): Blob {
  const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0))
  return new Blob([bytes], { type: mime })
}

interface Props {
  mail: Pick<Mail, 'id' | 'html' | 'remote_images' | 'inline_images'>
  showRemote: boolean
}

/** An image that cannot be shown (a tracker gone, a dead link) leaves its
 *  place empty, quietly. */
export function MailFrame({ mail, showRemote }: Props) {
  const { t } = useTranslation('mail')
  const frame = useRef<HTMLIFrameElement>(null)
  const [loaded, setLoaded] = useState(false)
  const [height, setHeight] = useState(240)
  const srcDoc = useMemo(() => buildFrameDocument(mail.html ?? ''), [mail.html])
  const urls = useRef<string[]>([])

  useEffect(() => {
    setLoaded(false)
    return () => {
      for (const u of urls.current) URL.revokeObjectURL(u)
      urls.current = []
    }
  }, [mail.id, srcDoc])

  const place = useCallback((cid: string, blob: Blob) => {
    const doc = frame.current?.contentDocument
    if (!doc) return
    const url = URL.createObjectURL(blob)
    urls.current.push(url)
    for (const img of Array.from(doc.querySelectorAll<HTMLImageElement>('img[data-cid]'))) {
      if (img.dataset.cid === cid) img.src = url
    }
  }, [])

  // Height follows the content; a layout wider than the frame is scaled
  // down to fit (a 600 px newsletter on a phone).
  useEffect(() => {
    if (!loaded) return
    const el = frame.current
    const doc = el?.contentDocument
    if (!el || !doc) return
    const fit = () => setHeight(fitToWidth(el, doc))
    fit()
    // In a later task: resizing the frame from inside the observer's own
    // callback would loop ("ResizeObserver loop completed…").
    let pending: ReturnType<typeof setTimeout> | undefined
    const observer = new ResizeObserver(() => {
      clearTimeout(pending)
      pending = setTimeout(fit, 0)
    })
    observer.observe(doc.body)
    observer.observe(el)
    return () => {
      clearTimeout(pending)
      observer.disconnect()
    }
  }, [loaded])

  useEffect(() => {
    if (!loaded || mail.inline_images === 0) return
    let cancelled = false
    getInlineImages(mail.id)
      .then((images) => {
        if (cancelled) return
        for (const img of images) place(img.cid, base64ToBlob(img.data, img.mime))
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [loaded, mail.id, mail.inline_images, place])

  useEffect(() => {
    if (!loaded || !showRemote || mail.remote_images === 0) return
    let cancelled = false
    const queue = Array.from({ length: mail.remote_images }, (_, n) => n)
    const worker = async () => {
      for (let n = queue.shift(); n !== undefined && !cancelled; n = queue.shift()) {
        try {
          const blob = await getRemoteImage(mail.id, n)
          if (!cancelled) place(`${REMOTE_IMAGE_PREFIX}${n}`, blob)
        } catch {
          // Left empty.
        }
      }
    }
    void Promise.all(Array.from({ length: 4 }, worker))
    return () => {
      cancelled = true
    }
  }, [loaded, showRemote, mail.id, mail.remote_images, place])

  return (
    <iframe
      ref={frame}
      title={t('mail.frameTitle')}
      // Never `allow-scripts`: see the comment at the top of this file.
      sandbox="allow-same-origin allow-popups allow-popups-to-escape-sandbox"
      referrerPolicy="no-referrer"
      srcDoc={srcDoc}
      onLoad={() => setLoaded(true)}
      style={{ height }}
      className="block w-full rounded-md border border-border bg-white"
    />
  )
}
