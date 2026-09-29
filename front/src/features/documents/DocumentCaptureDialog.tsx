import { useCallback, useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router'
import { toast } from 'sonner'
import { Camera, FileUp } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { useIsTouchDevice } from '@/hooks/use-is-touch-device'
import { apiErrorText } from '@/lib/errorMessages'
import { getMyModels, listAvailableModels, sameModel, type AvailableModel } from '@/lib/llm'
import {
  DOCUMENT_ACCEPT,
  carryValues,
  confirmDocument,
  readDocument,
  sendDocument,
  valuesToSend,
  type DocumentReading,
  type ReceivedDocument,
} from '@/lib/documents'
import { blockRoutePath, type Block } from '@/lib/types'
import { useEgressText } from '@/features/assistant/useEgressText'
import { closeDocumentCapture, installDocumentDrop, useDocumentCapture, type CaptureRequest } from './captureStore'
import { DocumentReview, unsureColumns, type ReviewDraft } from './DocumentReview'

type Phase =
  | { kind: 'pick' }
  | { kind: 'ready'; file: File }
  | { kind: 'sending'; file: File }
  | { kind: 'reading'; received: ReceivedDocument }
  | { kind: 'review'; received: ReceivedDocument; reading: DocumentReading; draft: ReviewDraft; saving: boolean }

/** `undefined` while loading, `null` when the person chose none. */
function useDocumentsModel(active: boolean): AvailableModel | null | undefined {
  const [model, setModel] = useState<AvailableModel | null | undefined>(undefined)
  useEffect(() => {
    if (!active) return
    let live = true
    setModel(undefined)
    Promise.all([getMyModels(), listAvailableModels()]).then(
      ([mine, all]) => {
        if (live) setModel(all.find((m) => sameModel(m, mine.documentsModel)) ?? null)
      },
      () => {
        if (live) setModel(null)
      },
    )
    return () => {
      live = false
    }
  }, [active])
  return model
}

function newEntryId(): string {
  return crypto.randomUUID()
}

/**
 * capture/photograph-documents — "Add a document", mounted once in the
 * shell. Pick (or drop) a photo or a PDF, see where it goes before it is
 * sent, wait while the model reads it, then check the proposed entry and
 * confirm or ignore it.
 */
export function DocumentCaptureDialog() {
  const request = useDocumentCapture()
  useEffect(() => installDocumentDrop(), [])
  if (!request) return null
  return <CaptureFlow request={request} />
}

function CaptureFlow({ request }: { request: CaptureRequest }) {
  const { t } = useTranslation('documents')
  const navigate = useNavigate()
  const egressText = useEgressText()
  const touch = useIsTouchDevice()
  const model = useDocumentsModel(true)
  const [phase, setPhase] = useState<Phase>(request.file ? { kind: 'ready', file: request.file } : { kind: 'pick' })
  const abort = useRef<AbortController | null>(null)
  const entryId = useRef(newEntryId())
  const photoInput = useRef<HTMLInputElement>(null)
  const fileInput = useRef<HTMLInputElement>(null)

  // A new request (another drop) starts over.
  useEffect(() => {
    setPhase(request.file ? { kind: 'ready', file: request.file } : { kind: 'pick' })
    entryId.current = newEntryId()
  }, [request])

  useEffect(() => () => abort.current?.abort(), [])

  const close = useCallback(() => {
    abort.current?.abort()
    closeDocumentCapture()
  }, [])

  const fail = useCallback(
    (err: unknown, back: Phase) => {
      if (err instanceof DOMException && err.name === 'AbortError') return
      toast.error(apiErrorText(err, t('errors.generic'), 'documents'))
      setPhase(back)
    },
    [t],
  )

  const openEntry = useCallback(
    (entry: Block, databaseName: string, alone: boolean) => {
      toast.success(t(alone ? 'done.filedAlone' : 'done.created', { name: databaseName || t('review.untitledDatabase') }), {
        action: { label: t('done.open'), onClick: () => navigate(blockRoutePath(entry)) },
      })
    },
    [navigate, t],
  )

  const send = useCallback(
    async (file: File) => {
      const ctrl = new AbortController()
      abort.current = ctrl
      setPhase({ kind: 'sending', file })
      let received: ReceivedDocument
      try {
        received = await sendDocument(file, ctrl.signal)
      } catch (err) {
        fail(err, { kind: 'pick' })
        return
      }
      setPhase({ kind: 'reading', received })
      try {
        const reading = await readDocument(received.captureId, ctrl.signal)
        const chosen = reading.databases.find((d) => d.id === reading.proposal.databaseId)
        if (reading.entry) {
          openEntry(reading.entry, chosen?.name ?? '', true)
          closeDocumentCapture()
          return
        }
        // The model hesitates: the database the person was on comes first.
        const preferred =
          reading.proposal.databaseConfidence === 'unsure' && request.databaseId
            ? reading.databases.find((d) => d.id === request.databaseId)
            : undefined
        const db = preferred ?? chosen ?? reading.databases[0]
        const values = db === chosen ? reading.proposal.values : carryValues(reading.proposal.values, db)
        setPhase({
          kind: 'review',
          received,
          reading,
          draft: { databaseId: db.id, title: reading.proposal.title, values },
          saving: false,
        })
      } catch (err) {
        fail(err, { kind: 'pick' })
      }
    },
    [fail, openEntry, request.databaseId],
  )

  const onPicked = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0]
    e.target.value = ''
    if (file) void send(file)
  }

  const confirm = async () => {
    if (phase.kind !== 'review') return
    const db = phase.reading.databases.find((d) => d.id === phase.draft.databaseId)
    if (!db) return
    setPhase({ ...phase, saving: true })
    try {
      const entry = await confirmDocument(phase.received.captureId, {
        databaseId: db.id,
        title: phase.draft.title.trim(),
        values: valuesToSend(phase.draft.values, db),
        id: entryId.current,
      })
      openEntry(entry, db.name, false)
      closeDocumentCapture()
    } catch (err) {
      fail(err, { ...phase, saving: false })
    }
  }

  const noModel = model === null
  const canSend = !!model
  const busy = phase.kind === 'sending' || phase.kind === 'reading'
  const wide = phase.kind === 'review'

  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogContent className={wide ? 'max-h-[90vh] overflow-y-auto sm:max-w-3xl' : 'sm:max-w-md'}>
        <DialogHeader>
          <DialogTitle>{t(wide ? 'review.heading' : 'dialog.title')}</DialogTitle>
          {!wide && (
            <DialogDescription>
              {model === undefined
                ? t('dialog.loadingModel')
                : noModel
                  ? t('dialog.noModel')
                  : t('dialog.egress', { model: model.label, egress: egressText(model.egress) })}
            </DialogDescription>
          )}
        </DialogHeader>

        {phase.kind === 'pick' && (
          <div className="flex flex-col gap-2">
            <input
              ref={photoInput}
              type="file"
              accept="image/*"
              capture="environment"
              className="hidden"
              onChange={onPicked}
              data-testid="document-photo-input"
            />
            <input
              ref={fileInput}
              type="file"
              accept={DOCUMENT_ACCEPT}
              className="hidden"
              onChange={onPicked}
              data-testid="document-file-input"
            />
            {touch && (
              <Button disabled={!canSend} onClick={() => photoInput.current?.click()}>
                <Camera size={16} className="mr-2" aria-hidden />
                {t('dialog.takePhoto')}
              </Button>
            )}
            <Button variant={touch ? 'outline' : 'default'} disabled={!canSend} onClick={() => fileInput.current?.click()}>
              <FileUp size={16} className="mr-2" aria-hidden />
              {t('dialog.chooseFile')}
            </Button>
            <p className="text-xs text-muted-foreground">{t('dialog.dropHint')}</p>
            {noModel && (
              <Button
                variant="link"
                onClick={() => {
                  close()
                  navigate('/settings#assistant')
                }}
              >
                {t('dialog.openSettings')}
              </Button>
            )}
          </div>
        )}

        {phase.kind === 'ready' && (
          <p className="text-sm">{t('dialog.readyFile', { name: phase.file.name })}</p>
        )}

        {busy && (
          <div className="flex flex-col gap-2" role="status" aria-live="polite">
            <p className="text-sm">{phase.kind === 'sending' ? t('progress.sending') : t('progress.reading')}</p>
            <div className="h-1.5 w-full overflow-hidden rounded-full bg-muted">
              <div
                className={`h-full rounded-full bg-primary transition-all duration-700 ${
                  phase.kind === 'sending' ? 'w-1/4' : 'w-3/4 animate-pulse'
                }`}
              />
            </div>
          </div>
        )}

        {phase.kind === 'review' && (
          <DocumentReview
            received={phase.received}
            databases={phase.reading.databases}
            draft={phase.draft}
            reason={phase.reading.proposal.reason}
            unsure={{
              database:
                phase.reading.proposal.databaseConfidence === 'unsure' ||
                phase.draft.databaseId !== phase.reading.proposal.databaseId,
              title: phase.reading.proposal.titleConfidence === 'unsure',
              columns:
                phase.draft.databaseId === phase.reading.proposal.databaseId
                  ? unsureColumns(phase.reading.proposal.confidence)
                  : new Set(),
            }}
            onChangeDatabase={(id) => {
              const to = phase.reading.databases.find((d) => d.id === id)
              if (!to) return
              setPhase({
                ...phase,
                draft: { ...phase.draft, databaseId: id, values: carryValues(phase.draft.values, to) },
              })
            }}
            onChange={(draft) => setPhase({ ...phase, draft })}
          />
        )}

        <DialogFooter>
          {phase.kind === 'ready' && (
            <>
              <Button variant="outline" onClick={close}>
                {t('dialog.cancel')}
              </Button>
              <Button disabled={!canSend} onClick={() => void send(phase.file)}>
                {t('dialog.send')}
              </Button>
            </>
          )}
          {busy && (
            <Button variant="outline" onClick={close}>
              {t('dialog.cancel')}
            </Button>
          )}
          {phase.kind === 'review' && (
            <>
              <Button variant="outline" onClick={close} disabled={phase.saving}>
                {t('review.ignore')}
              </Button>
              <Button onClick={() => void confirm()} disabled={phase.saving}>
                {t('review.confirm')}
              </Button>
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
