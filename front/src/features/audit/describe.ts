import type { AuditCategory, AuditEntry } from '@/lib/api'

export const CATEGORY_LABELS: Record<AuditCategory, string> = {
  sign_in: 'Sign-ins',
  permissions: 'Permissions',
  sharing: 'Share links',
  data: 'Exports & deletions',
  system: 'System',
  devices: 'Devices & calendar apps',
}

const ROLE_LABELS: Record<string, string> = {
  owner: 'owner',
  admin: 'admin',
  editor: 'editor',
  commenter: 'commenter',
  viewer: 'viewer',
}

function str(value: unknown): string | null {
  return typeof value === 'string' && value.trim() !== '' ? value : null
}

/** Who did it, in words. */
export function describeActor(entry: AuditEntry): string {
  switch (entry.actorType) {
    case 'user':
      return entry.actorLabel ?? 'A removed user'
    case 'guest':
      return 'A guest (share link)'
    case 'device':
      return entry.actorLabel ?? 'A device'
    case 'system':
      return 'Devotion'
    case 'anonymous':
      return entry.actorLabel ? `Someone as ${entry.actorLabel}` : 'Someone'
    default:
      return entry.actorLabel ?? entry.actorType
  }
}

/**
 * The object an event is about. The title only comes back for what the
 * reader may open; anything else is named by its kind, never guessed.
 */
function objectName(entry: AuditEntry): string {
  return entry.objectTitle ? `“${entry.objectTitle}”` : 'an item you cannot open'
}

const LOCKED_DOORS: Record<string, string> = {
  // Older rows: the password sign-in form, removed since.
  sign_in: 'signing in',
  setup: 'the setup screen',
  pairing: 'pairing a device',
  app_password: 'calendar apps',
  passkey: 'signing in with a passkey',
  device_request: 'asking a device to sign in',
  recovery: 'opening a recovery link',
}

/** What happened, as one sentence without the actor. */
export function describeEvent(entry: AuditEntry): string {
  const d = entry.details
  switch (entry.event) {
    case 'sign_in':
      if (d.setup === true) return 'created the owner account and signed in with a passkey'
      if (d.method === 'recovery') return 'signed in with a recovery link'
      return d.method === 'passkey'
        ? `signed in with the passkey ${str(d.passkey) ? `“${str(d.passkey)}”` : ''}`.trimEnd()
        : 'signed in'
    case 'sign_in_failed':
      return d.method === 'passkey' ? 'failed to sign in with a passkey' : 'failed to sign in'
    case 'sign_in_locked': {
      // access/rate-limit-sign-in — one line per lockout, not per try.
      const door = LOCKED_DOORS[str(d.surface) ?? ''] ?? 'signing in'
      const failures = typeof d.failures === 'number' ? d.failures : null
      const secs = typeof d.lockedSeconds === 'number' ? d.lockedSeconds : null
      const from = str(d.address) ? ` from ${str(d.address)}` : ''
      const tries = failures ? ` after ${failures} failed attempts` : ''
      const wait = secs ? `, for ${secs < 60 ? `${secs} s` : `${Math.round(secs / 60)} min`}` : ''
      return `was blocked from ${door}${tries}${from}${wait}`
    }
    case 'permission_granted': {
      const role = ROLE_LABELS[str(d.relation) ?? ''] ?? str(d.relation) ?? 'access'
      const who = str(d.subjectLabel) ?? 'someone'
      return `made ${who} ${role} of ${objectName(entry)}`
    }
    case 'permission_revoked': {
      const role = ROLE_LABELS[str(d.relation) ?? ''] ?? str(d.relation) ?? 'access'
      const who = str(d.subjectLabel) ?? 'someone'
      const cascaded = Array.isArray(d.cascadedIds) ? d.cascadedIds.length : 0
      const extra =
        cascaded > 0
          ? ` (and ${cascaded} access${cascaded === 1 ? '' : 'es'} they had given)`
          : ''
      return `removed ${who} as ${role} of ${objectName(entry)}${extra}`
    }
    case 'group_member_added':
      return `added ${str(d.userLabel) ?? 'someone'} to the ${str(d.groupName) ?? 'group'} group`
    case 'group_member_removed':
      return `removed ${str(d.userLabel) ?? 'someone'} from the ${str(d.groupName) ?? 'group'} group`
    case 'share_link_created':
      return `created a share link to ${objectName(entry)}`
    case 'share_link_revoked':
      return `revoked a share link to ${objectName(entry)}`
    case 'share_link_opened':
      return `opened ${objectName(entry)}`
    case 'data_exported':
      return 'downloaded an export of their data'
    case 'permanently_deleted': {
      const n = Array.isArray(d.deletedIds) ? d.deletedIds.length : 1
      return `permanently deleted ${n} item${n === 1 ? '' : 's'} from the trash`
    }
    case 'backup_restored':
      return str(d.backupCreatedAt)
        ? `restored the backup of ${new Date(String(d.backupCreatedAt)).toLocaleString()}`
        : 'restored a backup'
    case 'audit_purged': {
      const n = typeof d.deleted === 'number' ? d.deleted : 0
      return `removed ${n} event${n === 1 ? '' : 's'} older than ${String(d.retentionDays ?? '?')} days from this log`
    }
    case 'device_registered':
      return `registered the device ${str(d.name) ? `“${str(d.name)}”` : ''}`.trimEnd()
    case 'device_paired': {
      const approved = d.via === 'approval'
      if (d.kind === 'trusted') {
        return approved
          ? 'signed in on a new trusted device, approved from another one'
          : 'signed in by pairing a trusted device'
      }
      const name = str(d.name) ? ` “${str(d.name)}”` : ''
      return approved ? `joined as the approved device${name}` : `paired as the device${name}`
    }
    // access/sign-in-without-password
    case 'passkey_added': {
      const added = `added the passkey ${str(d.name) ? `“${str(d.name)}”` : ''}`.trimEnd()
      return d.recovery === true ? `${added} through a recovery link` : added
    }
    case 'recovery_link_issued': {
      const account = str(d.account) ? ` for ${str(d.account)}` : ''
      return `created a one-time recovery link${account} from the server's command line`
    }
    case 'recovery_link_used':
      return 'opened a recovery link and registered a new passkey'
    case 'passkey_removed':
      return `removed the passkey ${str(d.name) ? `“${str(d.name)}”` : ''}`.trimEnd()
    case 'device_requested': {
      const what = str(d.description) ?? 'a new device'
      return `asked to sign in from ${what}`
    }
    case 'device_request_approved': {
      const as = d.kind === 'restricted' ? 'a restricted device' : 'a trusted device'
      const name = str(d.name) ? ` “${str(d.name)}”` : ''
      return `approved a sign-in request, as ${as}${name}`
    }
    case 'device_request_denied':
      return d.reason === 'wrong_number'
        ? 'closed a sign-in request from a new device after three wrong numbers'
        : 'declined a sign-in request from a new device'
    case 'device_revoked':
      return 'revoked a device'
    case 'app_password_created':
      return `created the calendar app password ${str(d.name) ? `“${str(d.name)}”` : ''}`.trimEnd()
    case 'app_password_revoked':
      return 'revoked a calendar app password'
    default:
      return entry.event.replace(/_/g, ' ')
  }
}
