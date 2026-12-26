import { useMemo, type Dispatch, type MutableRefObject, type SetStateAction } from 'react'
import { useNavigate } from 'react-router'
import { toast } from 'sonner'
import { useTranslation } from 'react-i18next'
import { useEntryPath } from '@/lib/entryPath'
import { duplicatePage } from '@/lib/api'
import { trashBlock } from '@/features/offline/writes'
import type { Block } from '@/lib/types'
import { databaseErrorText } from './errorText'

/** The callbacks an EntryMenu takes; a missing one hides its item. */
export interface EntryActions {
  onOpen?: (entry: Block) => void
  onDuplicate?: (entry: Block) => void
  onDelete?: (entry: Block) => void
}

interface UseEntryActionsOptions {
  /** Guest / read-only surface: Open only. */
  readOnly: boolean
  setEntries: Dispatch<SetStateAction<Block[]>>
  /** The view's "newest refetch wins" counter (Bug D guard). */
  refetchSeqRef: MutableRefObject<number>
  refetchEntries: () => Promise<void>
  /** Defaults to the entry's full page. */
  onOpen?: (entry: Block) => void
}

/**
 * `platform/unify-item-menus` — the API side of the entry menu, shared
 * by every database view (they all hold `entries` behind the same
 * `refetchSeq` guard).
 *
 * The counter is bumped before and after each call so an in-flight
 * refetch that started earlier cannot bring a deleted entry back.
 * Delete drops the entry locally; Duplicate refetches, so the copy
 * lands where the server's order puts it. A refused duplicate (an entry
 * holding a nested database) surfaces as a toast.
 */
export function useEntryActions({
  readOnly,
  setEntries,
  refetchSeqRef,
  refetchEntries,
  onOpen,
}: UseEntryActionsOptions): EntryActions {
  const { t } = useTranslation('database')
  const navigate = useNavigate()
  const entryPath = useEntryPath()
  return useMemo(() => {
    const open = onOpen ?? ((entry: Block) => navigate(entryPath(entry.id)))
    if (readOnly) return { onOpen: open }
    return {
      onOpen: open,
      onDuplicate: async (entry: Block) => {
        refetchSeqRef.current++
        try {
          await duplicatePage(entry.id)
        } catch (err) {
          toast.error(databaseErrorText(err, t('entryMenu.duplicateFailed')))
          return
        }
        await refetchEntries()
      },
      onDelete: async (entry: Block) => {
        refetchSeqRef.current++
        try {
          await trashBlock(entry)
          refetchSeqRef.current++
          setEntries((prev) => prev.filter((e) => e.id !== entry.id))
        } catch (err) {
          toast.error(databaseErrorText(err, t('entryMenu.deleteFailed')))
        }
      },
    }
  }, [readOnly, setEntries, refetchSeqRef, refetchEntries, onOpen, navigate, entryPath, t])
}
