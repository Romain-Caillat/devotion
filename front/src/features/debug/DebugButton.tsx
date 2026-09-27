import { useTranslation } from 'react-i18next'
import { Bug } from 'lucide-react'
import { useDebugMode } from '@/lib/debugMode'
import { requestDebugPick } from './debugBus'

/** Sidebar footer entry, shown only while debug mode is on. */
export function DebugButton({ onStart }: { onStart?: () => void }) {
  const enabled = useDebugMode()
  const { t } = useTranslation('debug')
  if (!enabled) return null
  return (
    <button
      type="button"
      onClick={() => {
        onStart?.()
        requestDebugPick()
      }}
      className="flex w-full items-center gap-1.5 rounded px-2 py-1 text-left text-xs text-muted-foreground hover:bg-accent hover:text-foreground pointer-coarse:min-h-11"
    >
      <Bug size={14} aria-hidden />
      <span className="truncate">{t('button')}</span>
    </button>
  )
}
