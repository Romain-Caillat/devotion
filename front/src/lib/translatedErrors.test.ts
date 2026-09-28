import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import { ApiError, tooManyAttemptsMessage, updateBlock } from './api'
import { apiErrorMessage, codeText } from './errorMessages'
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

  it("fills a refusal's text with the values the server sent", () => {
    const err = new ApiError('Formula refers to …', 'VALIDATION_ERROR_FORMULA_UNKNOWN_COLUMN', undefined, 400, undefined, {
      column: 'Prix',
    })
    expect(apiErrorMessage(err)).toBe("The formula uses a column that does not exist: “Prix”.")
  })
})

describe('code texts with a cause', () => {
  it('says the cause when its code has a text, and stays whole without it', () => {
    expect(
      codeText('IMPORT_COLUMN_NOT_IMPORTED', { column: 'Total', reasonCode: 'VALIDATION_ERROR_FORMULA_SELF' }, 'import'),
    ).toBe('Column “Total” not imported: A formula cannot use its own column.')
    expect(codeText('IMPORT_COLUMN_NOT_IMPORTED', { column: 'Total', reasonCode: 'SOMETHING_NEW' }, 'import')).toBe(
      'Column “Total” not imported.',
    )
  })

  it('picks the plural form from the count', () => {
    expect(codeText('IMPORT_LINKS_OUTSIDE', { count: 1 }, 'import')).toBe('1 link points outside the archive: kept as text.')
    expect(codeText('IMPORT_LINKS_OUTSIDE', { count: 3 }, 'import')).toBe('3 links point outside the archive: kept as text.')
  })
})

describe('a body over the size limit', () => {
  afterEach(async () => {
    vi.restoreAllMocks()
    await i18n.changeLanguage('en')
  })

  it('says it is too large in the reader language, not the server plain text', async () => {
    await i18n.changeLanguage('fr')
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response('length limit exceeded', { status: 413, headers: { 'content-type': 'text/plain' } }),
    )
    const err = await updateBlock('b1', { title: 'x' }).catch((e: unknown) => e)
    expect(apiErrorMessage(err)).toContain('Trop volumineux pour être enregistré')
  })
})
