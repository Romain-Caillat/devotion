/**
 * access/enforce-encryption-tiers — who can open what, from the account's
 * passkeys and the wrapped copies of the newest level keys. Pure: the
 * panel renders it, the tests check it.
 */
import type { KeyCopy, Passkey } from '@/lib/api'
import type { Level } from '@/lib/crypto/keys'
import { currentCopies } from '@/lib/crypto/unlock'

export interface PasskeyAccess {
  id: string
  name: string
  secret: boolean
  yubikey: boolean
}

export interface ProtectionStatus {
  /** A Secret key exists: protection is on. */
  setUp: boolean
  /** A YubiKey key exists (it is made in the installed app). */
  yubikeyLevel: boolean
  passkeys: PasskeyAccess[]
  /** The paper card's creation date, `null` without a card. */
  cardCreatedAt: string | null
  /** How many passkeys open the YubiKey level: one means no backup. */
  yubikeys: number
}

export function protectionStatus(passkeys: Passkey[], copies: KeyCopy[]): ProtectionStatus {
  const newest = (level: Level) => currentCopies(copies, level)
  const holds = (level: Level, passkeyId: string) =>
    newest(level).some((c) => c.wrapper === 'passkey' && c.passkeyId === passkeyId)
  const rows = passkeys.map((p) => ({ id: p.id, name: p.name, secret: holds('secret', p.id), yubikey: holds('yubikey', p.id) }))
  const card = newest('secret').find((c) => c.wrapper === 'recovery')
  return {
    setUp: newest('secret').length > 0,
    yubikeyLevel: newest('yubikey').length > 0,
    passkeys: rows,
    cardCreatedAt: card?.createdAt ?? null,
    yubikeys: rows.filter((r) => r.yubikey).length,
  }
}
