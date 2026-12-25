import { useCallback, useEffect, useState } from 'react'
import { ArrowLeft } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { addWidget, ApiError } from '@/lib/api'
import { PICKABLE_WIDGET_TYPES, type Block, type PickableWidgetType } from '@/lib/types'
import { apiErrorMessage } from '@/lib/errorMessages'
import { LIVE_PANELS } from '@/lib/live'
import { PluginPanelList } from '@/features/plugins/PluginPanelList'
import { CollectionListPicker } from './CollectionListPicker'

interface WidgetPickerProps {
  /** Identifier of the dashboard the widget will be appended to. */
  dashboardId: string
  /** Visual children for the trigger button (label + optional icon).
   * The component renders its own `<PopoverTrigger>` which IS a
   * `<button>` — base-ui does not expose `asChild` slot composition,
   * so callers customise via `triggerClassName` and `triggerLabel`
   * instead of passing a wrapped element. */
  triggerLabel: React.ReactNode
  /** ClassName applied to the trigger button. Lets the empty-state CTA
   * and the dashboard-header `+ Widget` button each ship their own
   * style without forking the picker. */
  triggerClassName?: string
  /** Optional `aria-describedby` on the trigger — used by the empty
   * state to tie the helper sentence to the button. */
  triggerAriaDescribedBy?: string
  /** ARIA label on the trigger. Defaults to the translated "Add widget". */
  triggerAriaLabel?: string
  /** Called after `addWidget` resolves with the updated dashboard
   * `Block`. The parent (`DashboardView`) replaces its in-memory block
   * via `applyServerBlock`. */
  onWidgetAdded?: (updated: Block) => void
}

type Step = 'type' | 'source' | 'panel' | 'plugin'

/**
 * Story 3.2 — two-step widget picker. The user first picks a
 * `WidgetType`; for `text` we immediately call `addWidget` and close,
 * for `list` / `metrics` / `calendar` we advance to a collection
 * picker, for `live` to the choice of its panel.
 *
 * Wraps a shadcn `<Popover>`. The trigger is caller-supplied so the
 * empty-state CTA AND the dashboard-header `+ Widget` button can both
 * mount the same picker.
 *
 * Accessibility: `Esc` closes the popover (default popover behaviour);
 * the "Back" button on Step 2 returns to Step 1 without closing the
 * popover so the user can change their mind without re-clicking the
 * trigger.
 */
export function WidgetPicker({
  dashboardId,
  triggerLabel,
  triggerClassName,
  triggerAriaDescribedBy,
  triggerAriaLabel,
  onWidgetAdded,
}: WidgetPickerProps) {
  const { t } = useTranslation(['dashboard', 'common'])
  const [open, setOpen] = useState(false)
  const [step, setStep] = useState<Step>('type')
  const [pickedType, setPickedType] = useState<Exclude<PickableWidgetType, 'live' | 'plugin'> | null>(null)
  const [submitting, setSubmitting] = useState(false)

  const reset = useCallback(() => {
    setStep('type')
    setPickedType(null)
  }, [])

  const submit = useCallback(
    async (type: PickableWidgetType, dataSourceId: string | null, config?: Record<string, unknown>) => {
      if (submitting) return
      setSubmitting(true)
      try {
        const updated = await addWidget(dashboardId, { type, dataSourceId, ...(config && { config }) })
        onWidgetAdded?.(updated)
        setOpen(false)
        reset()
      } catch (err) {
        // Map structured codes per AC6.4 to specific toasts.
        if (err instanceof ApiError) {
          switch (err.code) {
            case 'VALIDATION_ERROR_WIDGET_DATA_SOURCE_FORBIDDEN':
              toast.error(t('picker.textNoSource'))
              break
            case 'VALIDATION_ERROR_WIDGET_DATA_SOURCE_INVALID':
              toast.error(t('source.gone'))
              break
            case 'VALIDATION_ERROR_WIDGET_DATA_SOURCE_TYPE':
              toast.error(t('source.notDatabase'))
              break
            default:
              toast.error(apiErrorMessage(err, 'dashboard') ?? t('picker.addFailed'), {
                duration: Infinity,
              })
          }
        } else {
          toast.error(apiErrorMessage(err, 'dashboard') ?? t('picker.addFailed'), {
            duration: Infinity,
          })
        }
      } finally {
        setSubmitting(false)
      }
    },
    [dashboardId, onWidgetAdded, reset, submitting, t],
  )

  const handleTypePick = useCallback(
    (type: PickableWidgetType) => {
      if (type === 'text') {
        // Skip Step 2 — Text widgets have no data source.
        void submit('text', null)
        return
      }
      if (type === 'live') {
        setStep('panel')
        return
      }
      if (type === 'plugin') {
        setStep('plugin')
        return
      }
      setPickedType(type)
      setStep('source')
    },
    [submit],
  )

  const handleOpenChange = useCallback(
    (next: boolean) => {
      setOpen(next)
      if (!next) reset()
    },
    [reset],
  )

  // Review patch (P6) — Esc on Step 2 returns to Step 1 instead of
  // closing the popover. base-ui registers its Esc-to-dismiss handler
  // at the document level, so a React `onKeyDown` on PopoverContent
  // (bubble phase) loses the race. We listen at document level in the
  // CAPTURE phase and call `stopImmediatePropagation` so base-ui's
  // handler never fires while Step 2 is active. The listener is only
  // installed when `open` and past Step 1, so Step 1 + Esc
  // still hits base-ui's default close behaviour.
  useEffect(() => {
    if (!open || step === 'type') return
    const handler = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return
      e.preventDefault()
      e.stopImmediatePropagation()
      reset()
    }
    document.addEventListener('keydown', handler, true)
    return () => document.removeEventListener('keydown', handler, true)
  }, [open, step, reset])

  return (
    <Popover open={open} onOpenChange={handleOpenChange}>
      <PopoverTrigger
        type="button"
        className={triggerClassName}
        aria-label={triggerAriaLabel ?? t('view.addWidgetAriaLabel')}
        aria-describedby={triggerAriaDescribedBy}
        aria-haspopup="dialog"
        aria-expanded={open}
        // Review patch (P14) — the inner `submitting` guard inside
        // `submit()` already prevents double-submit; disabling the
        // trigger blocked keyboard re-entry while a request was in
        // flight. Now the trigger stays interactive.
      >
        {triggerLabel}
      </PopoverTrigger>
      <PopoverContent
        sheet
        align="start"
        className="w-80 p-3"
        // Review patch (P11) — explicit dialog semantics so SR users
        // hear the documented popover-as-dialog contract from AC8.
        role="dialog"
        aria-modal="false"
        aria-label={t('picker.ariaLabel')}
      >
        {step === 'type' ? (
          <div className="flex flex-col gap-1">
            <h3 className="px-1 pb-2 text-sm font-medium">{t('picker.title')}</h3>
            {/* Review patch (P5) — these are command items (each click
             *  fires `addWidget` or advances to Step 2), NOT a
             *  selection list. Use `role="menu"` / `role="menuitem"`
             *  instead of the previous `listbox`/`option` which
             *  required `aria-selected` tracking the picked entry. */}
            <ul role="menu" aria-label={t('picker.typesAriaLabel')} className="flex flex-col gap-1">
              {PICKABLE_WIDGET_TYPES.map((type) => (
                <li key={type} role="none">
                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => handleTypePick(type)}
                    disabled={submitting}
                    className="w-full rounded px-2 py-1.5 text-left text-sm hover:bg-muted focus:outline-none focus:ring-1 focus:ring-ring disabled:opacity-50"
                  >
                    <div className="font-medium">{t(`widgetType.${type}.label`)}</div>
                    <div className="text-xs text-muted-foreground">
                      {t(`widgetType.${type}.description`)}
                    </div>
                  </button>
                </li>
              ))}
            </ul>
          </div>
        ) : (
          <div className="flex flex-col gap-2">
            <div className="flex items-center justify-between pb-1">
              <button
                type="button"
                onClick={reset}
                aria-label={t('picker.backAriaLabel')}
                className="inline-flex items-center gap-1 text-xs text-muted-foreground hover:text-foreground focus:outline-none focus:ring-1 focus:ring-ring"
              >
                <ArrowLeft size={12} aria-hidden /> {t('common:actions.back')}
              </button>
              <h3 className="text-sm font-medium">
                {step === 'panel' || step === 'plugin'
                  ? t('picker.pickPanel')
                  : pickedType
                    ? t(`picker.pickDatabaseFor.${pickedType}`)
                    : t('picker.pickDatabase')}
              </h3>
            </div>
            {step === 'panel' ? (
              <ul role="menu" aria-label={t('picker.pickPanel')} className="flex flex-col gap-1">
                {LIVE_PANELS.map((panel) => (
                  <li key={panel} role="none">
                    <button
                      type="button"
                      role="menuitem"
                      onClick={() => void submit('live', null, { panel })}
                      disabled={submitting}
                      className="w-full rounded px-2 py-1.5 text-left text-sm hover:bg-muted focus:outline-none focus:ring-1 focus:ring-ring disabled:opacity-50"
                    >
                      <div className="font-medium">{t(`live.panel.${panel}.label`)}</div>
                      <div className="text-xs text-muted-foreground">
                        {t(`live.panel.${panel}.description`)}
                      </div>
                    </button>
                  </li>
                ))}
              </ul>
            ) : step === 'plugin' ? (
              <PluginPanelList
                disabled={submitting}
                onPick={(plugin, panel) => void submit('plugin', null, { plugin, panel })}
              />
            ) : (
              <CollectionListPicker
                value={undefined}
                onSelect={(collectionId) => {
                  if (!pickedType) return
                  void submit(pickedType, collectionId)
                }}
              />
            )}
          </div>
        )}
      </PopoverContent>
    </Popover>
  )
}
