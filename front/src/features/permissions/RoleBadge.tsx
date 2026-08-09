import type { Relation } from '@/lib/types'

const ROLE_LABELS: Record<Relation, string> = {
  viewer: 'Viewer — can view',
  commenter: 'Commenter — can comment',
  editor: 'Editor — can edit',
  admin: 'Admin — can manage',
  owner: 'Owner — can manage',
}

/**
 * Story 4.3 — friendly-label badge for a permission relation. The wire
 * string ('viewer' / 'editor' / …) is intentionally hidden from the UX;
 * the friendly label is the only thing the user sees.
 */
export function RoleBadge({ relation }: { relation: Relation }) {
  return (
    <span
      className="inline-flex items-center rounded-md border border-border bg-muted px-2 py-0.5 text-xs font-medium text-muted-foreground"
      data-testid="role-badge"
      data-relation={relation}
    >
      {ROLE_LABELS[relation]}
    </span>
  )
}
