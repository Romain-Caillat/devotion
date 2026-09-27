import { describe, expect, it } from 'vitest'
import { detectLanguage } from './config'

describe('detectLanguage (platform/translate-the-interface)', () => {
  it('follows the browser when Devotion speaks its language', () => {
    expect(detectLanguage(null, ['en-GB', 'fr-FR'])).toBe('en')
    expect(detectLanguage(null, ['fr-CA'])).toBe('fr')
  })

  it('skips languages it does not speak, then falls back to French', () => {
    expect(detectLanguage(null, ['de-DE', 'en-US'])).toBe('en')
    expect(detectLanguage(null, ['de-DE', 'es'])).toBe('fr')
    expect(detectLanguage(null, [])).toBe('fr')
  })

  it('a choice made on this device beats the browser', () => {
    expect(detectLanguage('fr', ['en-US'])).toBe('fr')
    expect(detectLanguage('en', ['fr-FR'])).toBe('en')
  })

  it('ignores a stored value it does not know', () => {
    expect(detectLanguage('klingon', ['en-US'])).toBe('en')
  })
})
