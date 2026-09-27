import { useTranslation } from 'react-i18next'
import type { TFunction } from 'i18next'
import type { Relation } from '@/lib/types'

/** A role with what it allows, as the badge and the role picker show it. */
export function roleWithAbility(relation: Relation, t: TFunction<'permissions'>): string {
  switch (relation) {
    case 'viewer':
      return t('roles.viewerAbility')
    case 'commenter':
      return t('roles.commenterAbility')
    case 'editor':
      return t('roles.editorAbility')
    case 'admin':
      return t('roles.adminAbility')
    case 'owner':
      return t('roles.ownerAbility')
  }
}

/** A role's name alone. */
export function roleName(relation: Relation, t: TFunction<'permissions'>): string {
  switch (relation) {
    case 'viewer':
      return t('roles.viewer')
    case 'commenter':
      return t('roles.commenter')
    case 'editor':
      return t('roles.editor')
    case 'admin':
      return t('roles.admin')
    case 'owner':
      return t('roles.owner')
  }
}

/**
 * Story 4.3 — friendly-label badge for a permission relation. The wire
 * string ('viewer' / 'editor' / …) is intentionally hidden from the UX;
 * the friendly label is the only thing the user sees.
 */
export function RoleBadge({ relation }: { relation: Relation }) {
  const { t } = useTranslation('permissions')
  return (
    <span
      className="inline-flex items-center rounded-md border border-border bg-muted px-2 py-0.5 text-xs font-medium text-muted-foreground"
      data-testid="role-badge"
      data-relation={relation}
    >
      {roleWithAbility(relation, t)}
    </span>
  )
}
