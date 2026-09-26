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
  })
})
