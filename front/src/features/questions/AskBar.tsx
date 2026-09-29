import { Sparkles } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { useEgressText } from '@/features/assistant/useEgressText'
import type { QuestionModelState } from './useQuestionModel'

function isMac(): boolean {
  return typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent)
}

/**
 * intelligence/answer-questions — "Demander à Devotion", at the top of
 * the sidebar (Ctrl/⌘+Maj+K anywhere). Under it, where a question goes:
 * the chosen model's egress, or that no model is set up, with the way
 * to Réglages › Assistant.
 */
export function AskBar({
  model,
  onOpen,
  onOpenSettings,
}: {
  model: QuestionModelState
  onOpen: () => void
  onOpenSettings: () => void
}) {
  const { t } = useTranslation('questions')
  const egressText = useEgressText()
  return (
    <div className="px-2 pb-2">
      <button
        type="button"
        onClick={onOpen}
        aria-keyshortcuts="Meta+Shift+K Control+Shift+K"
        className="flex w-full items-center gap-2 rounded-md border border-border bg-background px-2 py-1.5 text-sm text-muted-foreground hover:bg-muted hover:text-foreground focus:outline-none focus-visible:ring-1 focus-visible:ring-ring pointer-coarse:min-h-11"
      >
        <Sparkles size={14} aria-hidden className="shrink-0" />
        <span className="flex-1 truncate text-left">{t('bar.placeholder')}</span>
        <kbd className="hidden rounded border border-border px-1 text-[10px] pointer-fine:inline-block">
          {isMac() ? t('bar.shortcutMac') : t('bar.shortcutOther')}
        </kbd>
      </button>
      {model.kind === 'ready' && (
        <p className="mt-1 truncate px-1 text-[11px] text-muted-foreground" data-testid="ask-egress">
          {egressText(model.model.egress)}
        </p>
      )}
      {model.kind === 'none' && (
        <p className="mt-1 px-1 text-[11px] text-muted-foreground">
          {t('bar.noModel')}
          {' · '}
          <button
            type="button"
            onClick={onOpenSettings}
            className="underline underline-offset-2 hover:text-foreground focus:outline-none focus-visible:ring-1 focus-visible:ring-ring"
          >
            {t('bar.openSettings')}
          </button>
        </p>
      )}
    </div>
  )
}
