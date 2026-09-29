import { useCallback } from 'react'
import { useTranslation } from 'react-i18next'
import { LOCAL_EGRESS } from '@/lib/llm'

/**
 * intelligence/configure-models — the mention every screen that uses a
 * model shows: "Stays at home" / "Sends excerpts to: OpenRouter".
 */
export function useEgressText(): (egress: string) => string {
  const { t } = useTranslation('assistant')
  return useCallback(
    (egress: string) => (egress === LOCAL_EGRESS ? t('egress.local') : t('egress.remote', { name: egress })),
    [t],
  )
}
