import { afterEach, beforeEach, describe, it, expect } from 'vitest'
import { i18n } from '@/i18n'
import type { AuditEntry } from '@/lib/api'
import { describeEvent } from './describe'

function entry(event: string, details: Record<string, unknown>): AuditEntry {
  return {
    id: 1,
    occurredAt: '2026-09-26T10:00:00Z',
    event,
    category: 'devices',
    actorType: 'user',
    actorId: 'u1',
    actorLabel: 'lina@example.test',
    objectId: null,
    objectTitle: null,
    details,
  } as AuditEntry
}

describe('journal wording (access/sign-in-without-password)', () => {
  it('tells a passkey sign-in and an approval apart from the older paths', () => {
    expect(describeEvent(entry('sign_in', { method: 'passkey', passkey: 'YubiKey' }))).toBe(
      'signed in with the passkey “YubiKey”',
    )
    expect(describeEvent(entry('sign_in', {}))).toBe('signed in')
    expect(
      describeEvent(entry('device_request_approved', { kind: 'restricted', name: 'Kitchen' })),
    ).toBe('approved a sign-in request, as a restricted device “Kitchen”')
    expect(describeEvent(entry('device_paired', { kind: 'trusted', via: 'approval' }))).toMatch(
      /approved from another one/,
    )
    expect(describeEvent(entry('device_request_denied', {}))).toMatch(/declined/)
    expect(describeEvent(entry('device_request_denied', { reason: 'wrong_number' }))).toMatch(/three wrong numbers/)
  })

  it('names the recovery path, from the command line to the new passkey', () => {
    expect(describeEvent(entry('recovery_link_issued', { account: 'lina@example.test' }))).toBe(
      "created a one-time recovery link for lina@example.test from the server's command line",
    )
    expect(describeEvent(entry('sign_in', { method: 'recovery' }))).toBe('signed in with a recovery link')
    expect(describeEvent(entry('passkey_added', { name: 'Safari on iPhone', recovery: true }))).toBe(
      'added the passkey “Safari on iPhone” through a recovery link',
    )
    expect(describeEvent(entry('sign_in_locked', { surface: 'recovery', failures: 20 }))).toBe(
      'was blocked from opening a recovery link after 20 failed attempts',
    )
  })
})

describe('journal wording in French (platform/translate-the-interface)', () => {
  beforeEach(async () => {
    await i18n.changeLanguage('fr')
  })
  afterEach(async () => {
    await i18n.changeLanguage('en')
  })

  it('uses French quotes and French plurals', () => {
    expect(describeEvent(entry('sign_in', { method: 'passkey', passkey: 'YubiKey' }))).toBe(
      "a ouvert une session avec la clé d'accès « YubiKey »",
    )
    expect(describeEvent(entry('permanently_deleted', { deletedIds: ['a'] }))).toBe(
      'a supprimé définitivement 1 élément de la corbeille',
    )
    expect(describeEvent(entry('permanently_deleted', { deletedIds: ['a', 'b', 'c'] }))).toBe(
      'a supprimé définitivement 3 éléments de la corbeille',
    )
    expect(
      describeEvent(entry('sign_in_locked', { surface: 'pairing', failures: 20, lockedSeconds: 120 })),
    ).toBe("a déclenché le blocage de l'association d'un appareil après 20 tentatives échouées, pour 2 min")
  })

  it('says which protection key went where (access/enforce-encryption-tiers)', () => {
    const both = [
      { id: 'c1', level: 'secret', keyVersion: 1 },
      { id: 'c2', level: 'yubikey', keyVersion: 1 },
    ]
    expect(
      describeEvent(
        entry('key_copies_added', { holder: 'passkey', passkey: 'YubiKey 5', approvedWith: 'YubiKey 5', copies: both }),
      ),
    ).toBe("a confié à la clé d'accès « YubiKey 5 » une copie des clés Secret et YubiKey")
    expect(
      describeEvent(entry('recovery_card_replaced', { holder: 'recovery_card', approvedWith: 'Touch ID', copies: [both[0]] })),
    ).toBe(
      "a remplacé la carte de récupération, en confirmant avec la clé d'accès « Touch ID » : les mots de l'ancienne n'ouvrent plus rien",
    )
    expect(
      describeEvent(
        entry('key_copy_removed', { holder: 'passkey', passkey: 'iPhone', approvedWith: 'Touch ID', copies: [both[0]] }),
      ),
    ).toBe("a retiré la copie de la clé Secret que gardait la clé d'accès « iPhone », en confirmant avec la clé d'accès « Touch ID »")
  })

  it('says which column was lowered, from what, and the passkey that confirmed it', () => {
    const lowered = (details: Record<string, unknown>) =>
      describeEvent({ ...entry('column_protection_lowered', details), objectTitle: 'Comptes' })
    expect(lowered({ column: 'IBAN', from: 'yubikey', to: null, approvedWith: 'YubiKey 5' })).toBe(
      "a rendu ordinaire la colonne « IBAN » de « Comptes », protégée jusque-là en YubiKey, en confirmant avec la clé d'accès « YubiKey 5 » : ce qui y sera écrit ensuite sera lisible",
    )
    expect(lowered({ column: 'IBAN', from: 'yubikey', to: 'secret', approvedWith: 'YubiKey 5' })).toBe(
      "a fait passer la colonne « IBAN » de « Comptes » de YubiKey à Secret, en confirmant avec la clé d'accès « YubiKey 5 »",
    )
  })
})

describe('key copies in the journal, in English (access/enforce-encryption-tiers)', () => {
  it('names the passkey or the card, the level, and the passkey that confirmed', () => {
    expect(
      describeEvent(
        entry('key_copies_added', {
          holder: 'recovery_card',
          approvedWith: 'Touch ID',
          copies: [{ id: 'c1', level: 'secret', keyVersion: 1 }],
        }),
      ),
    ).toBe('created the recovery card (a copy of the Secret key), confirming with the passkey “Touch ID”')
    expect(
      describeEvent(
        entry('passkey_removed', { name: 'Old phone', keyCopies: [{ level: 'secret', keyVersion: 1 }] }),
      ),
    ).toBe('removed the passkey “Old phone”, and with it its copy of the Secret key')
    expect(describeEvent(entry('passkey_removed', { name: 'Old phone' }))).toBe('removed the passkey “Old phone”')
  })
})

describe('mailboxes in the journal (capture/sync-mailboxes)', () => {
  it('names the mailbox address, and still reads without one', () => {
    expect(describeEvent(entry('mailbox_added', { address: 'lina@example.test' }))).toBe(
      'connected the mailbox lina@example.test',
    )
    expect(describeEvent(entry('mailbox_removed', { address: 'lina@example.test' }))).toBe(
      'removed the mailbox lina@example.test and its copied mails',
    )
    expect(describeEvent(entry('mailbox_removed', {}))).toBe('removed a mailbox and its copied mails')
  })
})

describe('the spending cap in the journal (intelligence/cap-model-spending)', () => {
  it('reads micro-euros as euros', () => {
    expect(describeEvent(entry('model_spending_cap_changed', { fromMicros: 10_000_000, toMicros: 2_500_000 }))).toBe(
      "set the models' monthly cap to €2.50 (was €10.00)",
    )
    expect(describeEvent(entry('model_spending_cap_reached', { capMicros: 2_500_000, totalMicros: 2_600_000 }))).toBe(
      "models' monthly cap reached (€2.50)",
    )
  })
})
