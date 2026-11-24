import { MoreHorizontal } from 'lucide-react'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import type { Block } from '@/lib/types'
import { documentAutoCreate, setDocumentAutoCreate } from '@/lib/documents'
import { CalendarEventMenu } from './CalendarEventMenu'
import { isInstalledApp } from '@/lib/crypto/session'
import { OFFLINE_POLICIES, type OfflinePolicy } from '@/lib/offline/policy'
import { useIsOffline } from '@/features/offline/useOffline'
import {
  offlinePolicyTexts,
  useChangeOfflinePolicy,
  useOfflinePolicy,
} from '@/features/offline/useOfflinePolicy'

/**
 * platform/work-offline, step 5 — the three-dot menu of a database
 * (full page, next to Share): what the database lets each device keep.
 * In the browser "Always available" carries a note (owner decision 6):
 * the local copy's key has no device protection there.
 */
export function DatabaseMenu({
  collection,
  onCollectionUpdated,
}: {
  collection: Block
  onCollectionUpdated: (updated: Block) => void
}) {
  const { t } = useTranslation(['database', 'documents'])
  const [savingAuto, setSavingAuto] = useState(false)
  const policy = useOfflinePolicy(collection.id)
  const change = useChangeOfflinePolicy()
  const offline = useIsOffline()
  const texts = offlinePolicyTexts()
  const web = !isInstalledApp()

  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={
          <button
            type="button"
            className="rounded-md p-1.5 text-muted-foreground hover:bg-muted hover:text-foreground pointer-coarse:p-3"
            aria-label={t('offlinePolicy.menuAriaLabel')}
          />
        }
      >
        <MoreHorizontal size={18} aria-hidden />
      </DropdownMenuTrigger>
      <DropdownMenuContent sheet align="end" className="w-80">
        <DropdownMenuGroup>
          <DropdownMenuLabel>{t('offlinePolicy.title')}</DropdownMenuLabel>
          <DropdownMenuRadioGroup
            value={policy}
            onValueChange={(next) => {
              void change(collection.id, next as OfflinePolicy).then((updated) => {
                if (updated) onCollectionUpdated(updated)
              })
            }}
          >
            {OFFLINE_POLICIES.map((p) => (
              <DropdownMenuRadioItem key={p} value={p} disabled={offline} closeOnClick>
                <span className="flex flex-col gap-0.5">
                  <span>{texts[p].label}</span>
                  <span className="text-xs text-muted-foreground">{texts[p].hint}</span>
                  {p === 'always' && (
                    <span className="text-xs text-muted-foreground">
                      {t(web ? 'offlinePolicy.webNote' : 'offlinePolicy.appNote')}
                    </span>
                  )}
                </span>
              </DropdownMenuRadioItem>
            ))}
          </DropdownMenuRadioGroup>
          {offline && (
            <p className="px-1.5 py-1 text-xs text-muted-foreground">{t('offlinePolicy.needsNetwork')}</p>
          )}
        </DropdownMenuGroup>
        <DropdownMenuSeparator />
        {/* capture/photograph-documents — documents read for this database
            become entries without confirmation when everything is sure. */}
        <DropdownMenuGroup>
          <DropdownMenuLabel>{t('documents:autoCreate.title')}</DropdownMenuLabel>
          <DropdownMenuCheckboxItem
            checked={documentAutoCreate(collection)}
            disabled={offline || savingAuto}
            onCheckedChange={(next) => {
              setSavingAuto(true)
              setDocumentAutoCreate(collection.id, next === true)
                .then(onCollectionUpdated, () => toast.error(t('documents:autoCreate.saveFailed')))
                .finally(() => setSavingAuto(false))
            }}
          >
            <span className="flex flex-col gap-0.5">
              <span>{t('documents:autoCreate.label')}</span>
              <span className="text-xs text-muted-foreground">{t('documents:autoCreate.hint')}</span>
            </span>
          </DropdownMenuCheckboxItem>
        </DropdownMenuGroup>
        <CalendarEventMenu
          collection={collection}
          onCollectionUpdated={onCollectionUpdated}
          disabled={offline}
        />
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
