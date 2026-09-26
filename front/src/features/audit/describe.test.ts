import { describe, it, expect } from 'vitest'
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
