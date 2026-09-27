import { useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { createRecoveryCard } from '@/lib/crypto/enrol'
import { generateRecoveryWords, normalizeWords } from '@/lib/crypto/recovery'
import { randomBytes } from '@/lib/crypto/bytes'
import { formatDate } from '@/lib/format'
import { protectionError } from './protectionError'

type Step = 'intro' | 'show' | 'confirm'

/** Three distinct positions (0-based) to type back, in order. */
export function confirmPositions(count = 24, asked = 3): number[] {
  const picked = new Set<number>()
  while (picked.size < asked) picked.add(randomBytes(1)[0] % count)
  return [...picked].sort((a, b) => a - b)
}

/**
 * Print the card from a detached frame: only the words and three lines
 * of text go to the printer, never the rest of the page. The frame is
 * removed right after (printing inside the installed app: NON MESURÉ).
 */
function printCard(words: string[], texts: { title: string; body: string; date: string }) {
  const frame = document.createElement('iframe')
  frame.setAttribute('aria-hidden', 'true')
  frame.style.position = 'fixed'
  frame.style.width = '0'
  frame.style.height = '0'
  frame.style.border = '0'
  document.body.appendChild(frame)
  const doc = frame.contentDocument
  const win = frame.contentWindow
  if (!doc || !win) {
    frame.remove()
    return
  }
  const el = (tag: string, text: string) => {
    const node = doc.createElement(tag)
    node.textContent = text
    return node
  }
  doc.body.style.fontFamily = 'ui-sans-serif, system-ui, sans-serif'
  doc.body.append(el('h1', texts.title), el('p', texts.body), el('p', texts.date))
  const list = doc.createElement('ol')
  list.style.columns = '3'
  list.style.fontSize = '16px'
  list.style.lineHeight = '2'
  for (const w of words) list.append(el('li', w))
  doc.body.append(list)
  win.focus()
  win.print()
  // Some engines print asynchronously: give them the frame a moment.
  window.setTimeout(() => frame.remove(), 1000)
}

/**
 * access/enforce-encryption-tiers — make (or remake) the paper recovery
 * card: the 24 words are generated here, shown once, printed or copied by
 * hand, typed back in part, and only then wrapped with the Secret key.
 * The words live in this dialog's state only and are dropped when it
 * closes; the server receives the wrapped key and nothing else.
 */
export function RecoveryCardDialog({
  open,
  replacing,
  onClose,
  onSaved,
}: {
  open: boolean
  /** A card exists already: the new one will replace it. */
  replacing: boolean
  onClose: () => void
  onSaved: () => void
}) {
  const { t } = useTranslation(['protection', 'common'])
  const [step, setStep] = useState<Step>('intro')
  const [words, setWords] = useState<string[]>([])
  const [written, setWritten] = useState(false)
  const [typed, setTyped] = useState<string[]>([])
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const positions = useMemo(() => (words.length ? confirmPositions(words.length) : []), [words])

  // Closing forgets everything, words first.
  useEffect(() => {
    if (open) return
    setWords([])
    setTyped([])
    setWritten(false)
    setStep('intro')
    setError(null)
  }, [open])

  const matches =
    positions.length > 0 && positions.every((p, i) => normalizeWords(typed[i] ?? '') === words[p])

  const save = async () => {
    if (!matches) {
      setError(t('card.mismatch'))
      return
    }
    setBusy(true)
    setError(null)
    try {
      await createRecoveryCard(words)
      toast.success(t('card.done'))
      onSaved()
      onClose()
    } catch (e) {
      setError(protectionError(e, t('card.failed')))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={(next) => !next && !busy && onClose()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{t('card.title')}</DialogTitle>
          <DialogDescription>{t('card.intro')}</DialogDescription>
        </DialogHeader>

        {step === 'intro' && (
          <div className="flex flex-col gap-2">
            {replacing && <p className="font-medium">{t('card.regenerateWarning')}</p>}
            <p className="text-muted-foreground">{t('card.keepSafe')}</p>
          </div>
        )}

        {step === 'show' && (
          <div className="flex flex-col gap-3">
            <ol
              aria-label={t('card.wordsAriaLabel')}
              className="grid grid-cols-2 gap-x-6 gap-y-1 rounded-md border border-border p-3 font-mono sm:grid-cols-3"
            >
              {words.map((w, i) => (
                <li key={i} className="flex gap-2">
                  <span className="w-6 text-right text-muted-foreground">{i + 1}</span>
                  <span>{w}</span>
                </li>
              ))}
            </ol>
            <label className="flex items-center gap-2">
              <input type="checkbox" checked={written} onChange={(e) => setWritten(e.target.checked)} />
              <span>{t('card.written')}</span>
            </label>
          </div>
        )}

        {step === 'confirm' && (
          <form
            className="flex flex-col gap-3"
            onSubmit={(e) => {
              e.preventDefault()
              void save()
            }}
          >
            <p className="text-muted-foreground">{t('card.confirmIntro')}</p>
            {positions.map((p, i) => (
              <label key={p} className="flex flex-col gap-1">
                <span className="font-medium">{t('card.wordN', { n: p + 1 })}</span>
                <Input
                  autoFocus={i === 0}
                  autoComplete="off"
                  autoCapitalize="none"
                  spellCheck={false}
                  value={typed[i] ?? ''}
                  onChange={(e) => {
                    const next = [...typed]
                    next[i] = e.target.value
                    setTyped(next)
                  }}
                />
              </label>
            ))}
            {busy && <p className="text-muted-foreground">{t('card.saving')}</p>}
            <button type="submit" hidden />
          </form>
        )}

        {error && (
          <p role="alert" className="text-destructive">
            {error}
          </p>
        )}

        <DialogFooter>
          <Button variant="ghost" onClick={onClose} disabled={busy}>
            {t('common:actions.cancel')}
          </Button>
          {step === 'intro' && (
            <Button
              onClick={() => {
                setWords(generateRecoveryWords())
                setStep('show')
              }}
            >
              {t('card.generate')}
            </Button>
          )}
          {step === 'show' && (
            <>
              <Button
                variant="outline"
                onClick={() =>
                  printCard(words, {
                    title: t('card.printTitle'),
                    body: t('card.printBody'),
                    date: t('card.printDate', { date: formatDate(new Date()) }),
                  })
                }
              >
                {t('card.print')}
              </Button>
              <Button disabled={!written} onClick={() => setStep('confirm')}>
                {t('card.next')}
              </Button>
            </>
          )}
          {step === 'confirm' && (
            <Button variant="outline" onClick={() => setStep('show')} disabled={busy}>
              {t('common:actions.back')}
            </Button>
          )}
          {step === 'confirm' && (
            <Button disabled={!matches || busy} onClick={() => void save()}>
              {t('card.save')}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
