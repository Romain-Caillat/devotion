import { Database, FileText, ListFilter } from 'lucide-react'
import { useTranslation } from 'react-i18next'
import { blockIcon, type Block } from '@/lib/types'

interface BlockIconProps {
  block: Block
  size?: number
  className?: string
}

/**
 * Picks the right leading icon for a block in lists (sidebar, search,
 * breadcrumbs). Resolution order:
 *   1. If the block has a custom emoji/icon in `properties.icon`, render
 *      that (character, not a Lucide icon).
 *   2. If the block is a collection, render the Database icon.
 *   3. Otherwise render the FileText icon.
 *
 * Centralizing this removes a triplicated ternary and means that adding
 * a new block kind in the future (e.g. `kanban`) only touches one file.
 */
export function BlockIcon({ block, size = 14, className = '' }: BlockIconProps) {
  const { t } = useTranslation('shell')
  const icon = blockIcon(block)
  if (icon) {
    return (
      <span
        className={`shrink-0 text-base leading-none ${className}`}
        aria-hidden="true"
      >
        {icon}
      </span>
    )
  }
  if (block.type === 'collection') {
    return (
      <Database
        size={size}
        className={`shrink-0 text-muted-foreground ${className}`}
        aria-label={t('kind.database')}
      />
    )
  }
  if (block.type === 'global-view') {
    return (
      <ListFilter
        size={size}
        className={`shrink-0 text-muted-foreground ${className}`}
        aria-label={t('kind.view')}
      />
    )
  }
  return <FileText size={size} className={`shrink-0 text-muted-foreground ${className}`} />
}
