import { useCallback, useEffect, useState } from 'react'
import { getMyModels, listAvailableModels, sameModel, type AvailableModel } from '@/lib/llm'

export type QuestionModelState =
  | { kind: 'loading' }
  | { kind: 'none' }
  | { kind: 'unknown' }
  | { kind: 'ready'; model: AvailableModel }

/**
 * The person's model for questions, to say under the bar where a
 * question goes ("Reste chez vous" / "Envoie des extraits à : X"), or
 * that none is chosen. `unknown` when the list could not be read (the
 * question itself still says what happened). `reload` after a change in
 * Réglages › Assistant.
 */
export function useQuestionModel(): { state: QuestionModelState; reload: () => void } {
  const [state, setState] = useState<QuestionModelState>({ kind: 'loading' })
  const reload = useCallback(() => {
    let cancelled = false
    Promise.all([getMyModels(), listAvailableModels()])
      .then(([mine, available]) => {
        if (cancelled) return
        const choice = mine.questionsModel
        const model = choice ? available.find((m) => sameModel(m, choice)) : undefined
        setState(model ? { kind: 'ready', model } : { kind: 'none' })
      })
      .catch(() => {
        if (!cancelled) setState({ kind: 'unknown' })
      })
    return () => {
      cancelled = true
    }
  }, [])
  useEffect(() => reload(), [reload])
  return { state, reload }
}
