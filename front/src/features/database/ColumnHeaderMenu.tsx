import { ArrowDown, ArrowUp, EyeOff } from 'lucide-react'
import { useTranslation } from 'react-i18next'

import { ItemMenuItem } from '@/components/ui/item-menu'
import type { Property, SortDirection, ViewConfig } from '@/lib/types'
import { isSortable } from './SortPopover'

interface ColumnHeaderMenuProps {
  property: Property
  config: ViewConfig
  onConfigChange: (next: ViewConfig) => void
  /** The title column cannot be hidden. */
  canHide: boolean
}

/**
 * `platform/unify-item-menus` — the quick actions of a table column
 * header, shown after "Edit property" in its item menu: sort the view
 * by this column (replacing the current sorts, as the header is a
 * one-click shortcut; the toolbar keeps multi-column sorting) and hide
 * it from this view. "Delete property" is added by `PropertyEditor`,
 * which owns its confirm (this content unmounts with the menu).
 */
export function ColumnHeaderMenu({
  property,
  config,
  onConfigChange,
  canHide,
}: ColumnHeaderMenuProps) {
  const { t } = useTranslation('database')
  const sortBy = (direction: SortDirection) =>
    onConfigChange({ ...config, sorts: [{ property: property.name, direction }] })

  return (
    <>
      {isSortable(property) && (
        <>
          <ItemMenuItem onClick={() => sortBy('asc')}>
            <ArrowUp size={14} aria-hidden />
            {t('columnMenu.sortAscending')}
          </ItemMenuItem>
          <ItemMenuItem onClick={() => sortBy('desc')}>
            <ArrowDown size={14} aria-hidden />
            {t('columnMenu.sortDescending')}
          </ItemMenuItem>
        </>
      )}
      {canHide && (
        <ItemMenuItem
          onClick={() =>
            onConfigChange({
              ...config,
              hiddenProperties: [...config.hiddenProperties, property.name],
            })
          }
        >
          <EyeOff size={14} aria-hidden />
          {t('columnMenu.hide')}
        </ItemMenuItem>
      )}
    </>
  )
}
