import { i18n } from '@/i18n'
import type { AuditCategory, AuditEntry } from '@/lib/api'
import { formatCurrency, formatDateTime } from '@/lib/format'

/**
 * access/build-audit-log — the journal in words, in the language on
 * screen. Plain functions: they read the language at call time, so
 * call them while rendering. Names, titles and addresses come from the
 * server as they are; everything around them is translated.
 */

function tr() {
  return i18n.getFixedT(null, 'audit')
}

/** The kinds of events, in filter order. */
export const CATEGORIES: AuditCategory[] = ['sign_in', 'permissions', 'sharing', 'data', 'system', 'devices']

export function categoryLabel(category: AuditCategory): string {
  const t = tr()
  switch (category) {
    case 'sign_in':
      return t('categories.signIn')
    case 'permissions':
      return t('categories.permissions')
    case 'sharing':
      return t('categories.sharing')
    case 'data':
      return t('categories.data')
    case 'system':
      return t('categories.system')
    case 'devices':
      return t('categories.devices')
  }
}

function roleLabel(relation: string | null): string {
  const t = tr()
  switch (relation) {
    case 'owner':
      return t('roles.owner')
    case 'admin':
      return t('roles.admin')
    case 'editor':
      return t('roles.editor')
    case 'commenter':
      return t('roles.commenter')
    case 'viewer':
      return t('roles.viewer')
    case null:
      return t('roles.access')
    default:
      return relation
  }
}

function lockedDoor(surface: string | null): string {
  const t = tr()
  switch (surface) {
    case 'setup':
      return t('doors.setup')
    case 'pairing':
      return t('doors.pairing')
    case 'app_password':
      return t('doors.appPassword')
    case 'passkey':
      return t('doors.passkey')
    case 'device_request':
      return t('doors.deviceRequest')
    case 'recovery':
      return t('doors.recovery')
    // Older rows: the password sign-in form, removed since.
    default:
      return t('doors.signIn')
  }
}

/** A micro-euro amount from the journal, as money ("10,00 €"). */
function euros(value: unknown): string {
  return formatCurrency(typeof value === 'number' ? value / 1_000_000 : 0)
}

function str(value: unknown): string | null {
  return typeof value === 'string' && value.trim() !== '' ? value : null
}

/** A name in quotes, or nothing. */
function quoted(value: unknown): string {
  const name = str(value)
  return name ? tr()('quoted', { name }) : ''
}

/**
 * access/enforce-encryption-tiers — which protection keys a list of
 * copies (`[{ level, keyVersion }]`) is about.
 */
function keyLevels(copies: unknown): string {
  const t = tr()
  const levels = new Set(
    Array.isArray(copies) ? copies.map((c) => (c as { level?: unknown } | null)?.level) : [],
  )
  if (levels.has('secret') && levels.has('yubikey')) return t('keyLevels.both')
  if (levels.has('yubikey')) return t('keyLevels.yubikey')
  return t('keyLevels.secret')
}

/** Who did it, in words. */
export function describeActor(entry: AuditEntry): string {
  const t = tr()
  switch (entry.actorType) {
    case 'user':
      return entry.actorLabel ?? t('actors.removedUser')
    case 'guest':
      return t('actors.guest')
    case 'device':
      return entry.actorLabel ?? t('actors.device')
    case 'system':
      return 'Devotion'
    case 'anonymous':
      return entry.actorLabel ? t('actors.someoneAs', { label: entry.actorLabel }) : t('actors.someone')
    default:
      return entry.actorLabel ?? entry.actorType
  }
}

/**
 * The object an event is about. The title only comes back for what the
 * reader may open; anything else is named by its kind, never guessed.
 */
function objectName(entry: AuditEntry): string {
  // An empty title is an untitled page the reader may open.
  if (entry.objectTitle == null) return tr()('object.hidden')
  return quoted(entry.objectTitle || i18n.t('common:untitled'))
}

/** What happened, as one sentence without the actor. */
export function describeEvent(entry: AuditEntry): string {
  const t = tr()
  const d = entry.details
  switch (entry.event) {
    case 'sign_in':
      if (d.setup === true) return t('events.signInSetup')
      if (d.method === 'recovery') return t('events.signInRecovery')
      if (d.method !== 'passkey') return t('events.signIn')
      return str(d.passkey)
        ? t('events.signInPasskeyNamed', { name: quoted(d.passkey) })
        : t('events.signInPasskey')
    case 'sign_in_failed':
      return d.method === 'passkey' ? t('events.signInFailedPasskey') : t('events.signInFailed')
    case 'sign_in_locked': {
      // access/rate-limit-sign-in — one line per lockout, not per try.
      const failures = typeof d.failures === 'number' ? d.failures : null
      const secs = typeof d.lockedSeconds === 'number' ? d.lockedSeconds : null
      const address = str(d.address)
      const duration = secs
        ? secs < 60
          ? t('lock.seconds', { n: secs })
          : t('lock.minutes', { n: Math.round(secs / 60) })
        : null
      return t('events.signInLocked', {
        door: lockedDoor(str(d.surface)),
        tries: failures ? t('lock.tries', { count: failures }) : '',
        from: address ? t('lock.from', { address }) : '',
        wait: duration ? t('lock.wait', { duration }) : '',
      })
    }
    case 'permission_granted':
      return t('events.permissionGranted', {
        who: str(d.subjectLabel) ?? t('someone'),
        role: roleLabel(str(d.relation)),
        object: objectName(entry),
      })
    case 'permission_revoked': {
      const cascaded = Array.isArray(d.cascadedIds) ? d.cascadedIds.length : 0
      return t('events.permissionRevoked', {
        who: str(d.subjectLabel) ?? t('someone'),
        role: roleLabel(str(d.relation)),
        object: objectName(entry),
        extra: cascaded > 0 ? t('events.cascaded', { count: cascaded }) : '',
      })
    }
    case 'group_member_added':
      return t('events.groupMemberAdded', {
        who: str(d.userLabel) ?? t('someone'),
        group: str(d.groupName) ?? t('group'),
      })
    case 'group_member_removed':
      return t('events.groupMemberRemoved', {
        who: str(d.userLabel) ?? t('someone'),
        group: str(d.groupName) ?? t('group'),
      })
    case 'share_link_created':
      return t('events.shareLinkCreated', { object: objectName(entry) })
    case 'share_link_revoked':
      return t('events.shareLinkRevoked', { object: objectName(entry) })
    case 'share_link_opened':
      return t('events.shareLinkOpened', { object: objectName(entry) })
    case 'data_exported':
      return t('events.dataExported')
    // editor/run-action-buttons
    case 'action_run':
      return d.outcome === 'failed'
        ? t('events.actionRunFailed', { label: quoted(d.label), object: objectName(entry), step: String(d.failedStep ?? '?') })
        : t('events.actionRun', { label: quoted(d.label), object: objectName(entry) })
    // intelligence/configure-models
    case 'model_called': {
      const values = { model: quoted(d.model), egress: str(d.egress) ?? '?' }
      const local = d.egress === 'local'
      if (d.purpose === 'documents') {
        return local ? t('events.modelCalledDocumentsLocal', values) : t('events.modelCalledDocuments', values)
      }
      return local ? t('events.modelCalledQuestionsLocal', values) : t('events.modelCalledQuestions', values)
    }
    // intelligence/answer-questions
    case 'question_asked':
      return t('events.questionAsked', { count: typeof d.citations === 'number' ? d.citations : 0 })
    // capture/photograph-documents
    case 'document_read':
      return d.autoCreated === true
        ? t('events.documentReadFiled', { object: objectName(entry) })
        : t('events.documentRead', { object: objectName(entry) })
    case 'permanently_deleted': {
      const n = Array.isArray(d.deletedIds) ? d.deletedIds.length : 1
      return t('events.permanentlyDeleted', { count: n })
    }
    case 'backup_restored': {
      const at = str(d.backupCreatedAt) ? new Date(String(d.backupCreatedAt)) : null
      return at && !Number.isNaN(at.getTime())
        ? t('events.backupRestoredAt', { date: formatDateTime(at) })
        : t('events.backupRestored')
    }
    case 'audit_purged': {
      const n = typeof d.deleted === 'number' ? d.deleted : 0
      return t('events.auditPurged', { count: n, days: String(d.retentionDays ?? '?') })
    }
    case 'device_registered':
      return str(d.name)
        ? t('events.deviceRegisteredNamed', { name: quoted(d.name) })
        : t('events.deviceRegistered')
    case 'device_paired': {
      const approved = d.via === 'approval'
      if (d.kind === 'trusted') {
        return approved ? t('events.devicePairedTrustedApproved') : t('events.devicePairedTrusted')
      }
      if (str(d.name)) {
        return approved
          ? t('events.devicePairedApprovedNamed', { name: quoted(d.name) })
          : t('events.devicePairedNamed', { name: quoted(d.name) })
      }
      return approved ? t('events.devicePairedApproved') : t('events.devicePaired')
    }
    // access/sign-in-without-password
    case 'passkey_added': {
      const recovery = d.recovery === true
      if (str(d.name)) {
        return recovery
          ? t('events.passkeyAddedNamedRecovery', { name: quoted(d.name) })
          : t('events.passkeyAddedNamed', { name: quoted(d.name) })
      }
      return recovery ? t('events.passkeyAddedRecovery') : t('events.passkeyAdded')
    }
    case 'recovery_link_issued':
      return str(d.account)
        ? t('events.recoveryLinkIssuedFor', { account: str(d.account) })
        : t('events.recoveryLinkIssued')
    case 'recovery_link_used':
      return t('events.recoveryLinkUsed')
    case 'passkey_removed':
      if (str(d.name) && Array.isArray(d.keyCopies) && d.keyCopies.length > 0) {
        return t('events.passkeyRemovedNamedWithCopies', { name: quoted(d.name), levels: keyLevels(d.keyCopies) })
      }
      return str(d.name)
        ? t('events.passkeyRemovedNamed', { name: quoted(d.name) })
        : t('events.passkeyRemoved')
    // access/enforce-encryption-tiers — copies of the protection keys.
    case 'key_copies_added':
      return d.holder === 'recovery_card'
        ? t('events.recoveryCardCreated', { by: quoted(d.approvedWith) })
        : t('events.keyCopiesAdded', { name: quoted(d.passkey), levels: keyLevels(d.copies) })
    case 'recovery_card_replaced':
      return t('events.recoveryCardReplaced', { by: quoted(d.approvedWith) })
    case 'column_protection_lowered':
      return d.to === 'secret'
        ? t('events.columnProtectionLoweredToSecret', {
            column: quoted(d.column),
            object: objectName(entry),
            by: quoted(d.approvedWith),
          })
        : t('events.columnProtectionLowered', {
            column: quoted(d.column),
            object: objectName(entry),
            from: t(d.from === 'yubikey' ? 'protectionLevel.yubikey' : 'protectionLevel.secret'),
            by: quoted(d.approvedWith),
          })
    case 'key_copy_removed':
      return d.holder === 'recovery_card'
        ? t('events.recoveryCardRemoved', { by: quoted(d.approvedWith) })
        : t('events.keyCopyRemoved', {
            name: quoted(d.passkey),
            levels: keyLevels(d.copies),
            by: quoted(d.approvedWith),
          })
    case 'device_requested':
      return str(d.description)
        ? t('events.deviceRequested', { what: str(d.description) })
        : t('events.deviceRequestedUnknown')
    case 'device_request_approved': {
      const restricted = d.kind === 'restricted'
      if (str(d.name)) {
        return restricted
          ? t('events.deviceRequestApprovedRestrictedNamed', { name: quoted(d.name) })
          : t('events.deviceRequestApprovedTrustedNamed', { name: quoted(d.name) })
      }
      return restricted
        ? t('events.deviceRequestApprovedRestricted')
        : t('events.deviceRequestApprovedTrusted')
    }
    case 'device_request_denied':
      return d.reason === 'wrong_number'
        ? t('events.deviceRequestClosed')
        : t('events.deviceRequestDenied')
    case 'device_revoked':
      return t('events.deviceRevoked')
    case 'app_password_created':
      return str(d.name)
        ? t('events.appPasswordCreatedNamed', { name: quoted(d.name) })
        : t('events.appPasswordCreated')
    case 'app_password_revoked':
      return t('events.appPasswordRevoked')
    case 'agent_token_created':
      return str(d.name)
        ? t('events.agentTokenCreatedNamed', { name: quoted(d.name) })
        : t('events.agentTokenCreated')
    case 'agent_token_revoked':
      return t('events.agentTokenRevoked')
    // intelligence/connect-claude-everywhere — the tool and the agent,
    // never what it read or wrote.
    case 'agent_called':
      return t('events.agentCalled', { tool: str(d.tool) ?? '', agent: quoted(d.agent) })
    // capture/sync-mailboxes — which address, never the password.
    case 'mailbox_added':
      return str(d.address)
        ? t('events.mailboxAddedNamed', { address: str(d.address) })
        : t('events.mailboxAdded')
    case 'mailbox_removed':
      return str(d.address)
        ? t('events.mailboxRemovedNamed', { address: str(d.address) })
        : t('events.mailboxRemoved')
    // capture/send-mails — never recipients or subject.
    case 'mail_sent':
      return t('events.mailSent')
    // intelligence/cap-model-spending — amounts are micro-euros.
    case 'model_spending_cap_changed':
      return t('events.spendingCapChanged', { from: euros(d.fromMicros), to: euros(d.toMicros) })
    case 'model_spending_cap_reached':
      return t('events.spendingCapReached', { cap: euros(d.capMicros) })
    // plugins/declare-capabilities — which plugin, which action; never
    // the value sent.
    case 'plugin_approved':
      return t('events.pluginApproved', { plugin: quoted(d.plugin) })
    case 'plugin_removed':
      return t('events.pluginRemoved', { plugin: quoted(d.plugin) })
    case 'plugin_acted':
      return t(d.ok === false ? 'events.pluginActedRefused' : 'events.pluginActed', {
        plugin: quoted(d.plugin),
        action: quoted(d.action),
      })
    default:
      // An event this version does not know yet: its raw name.
      return entry.event.replace(/_/g, ' ')
  }
}
