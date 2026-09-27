import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { i18n } from '@/i18n'
import { ApiError, tooManyAttemptsMessage } from './api'
import { apiErrorMessage } from './errorMessages'
import { passkeyErrorMessage } from './passkeyErrors'

// platform/translate-the-interface — lib/ error texts follow the
// language on screen, plurals included.

const throttled = (secs?: number) =>
  tooManyAttemptsMessage(new ApiError('x', 'TOO_MANY_ATTEMPTS', undefined, 429, secs))

describe('lib error messages in French', () => {
  beforeEach(async () => {
    await i18n.changeLanguage('fr')
  })
  afterEach(async () => {
    await i18n.changeLanguage('en')
  })

  it('says how long to wait, with French plurals', () => {
    expect(throttled(1)).toBe(
      'Trop de tentatives échouées. Par sécurité, réessayez dans 1 seconde.',
    )
    expect(throttled(30)).toContain('dans 30 secondes.')
    expect(throttled(60)).toContain('dans 1 minute.')
    expect(throttled(61)).toContain('dans 2 minutes.')
    expect(throttled()).toContain('dans quelques minutes.')
  })

  it('translates a passkey refusal by its server code', () => {
    expect(passkeyErrorMessage(new ApiError('last one', 'LAST_PASSKEY', undefined, 409), 'x')).toBe(
      "C'est votre seul moyen de vous connecter. Ajoutez une autre clé d'accès avant de retirer celle-ci.",
    )
  })

  it('recognises a code carried in the message', () => {
    expect(
      passkeyErrorMessage(new ApiError('PASSKEYS_UNAVAILABLE', 'INTERNAL_ERROR', undefined, 503), 'x'),
    ).toContain('Ce serveur ne peut pas encore utiliser les clés d')
  })

  it('keeps the caller fallback for an unknown code', () => {
    expect(passkeyErrorMessage(new ApiError('boom', 'SOMETHING_NEW', undefined, 500), 'Échec')).toBe(
      'Échec',
    )
  })
})

describe('apiErrorMessage', () => {
  it("prefers the screen's own wording over the shared one", () => {
    const err = new ApiError('bad', 'INVALID_SETUP_TOKEN', undefined, 400)
    expect(apiErrorMessage(err)).toBeNull()
    expect(apiErrorMessage(err, 'auth')).toBe(
      'This setup code is not valid. Copy it again from the server log.',
    )
  })

  it('never returns the server sentence', () => {
    expect(apiErrorMessage(new ApiError('Some English text', 'VALIDATION_ERROR', undefined, 400))).toBeNull()
    expect(apiErrorMessage(new Error('LAST_PASSKEY'))).toBeNull()
  })
})
