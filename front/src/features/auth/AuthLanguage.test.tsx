import { describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { i18n } from '@/i18n'
import { LANGUAGE_STORAGE_KEY, detectLanguage } from '@/i18n/config'
import { LanguagePicker } from '@/components/LanguagePicker'

vi.mock('@/lib/auth', () => ({
  useAuth: () => ({ adoptSession: vi.fn() }),
}))
vi.mock('@/lib/webauthn', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/webauthn')>()
  return { ...actual, passkeysSupported: () => true }
})

import { LoginForm } from './LoginForm'

// platform/translate-the-interface — the sign-in screen speaks the
// household's language, and the choice made there sticks.
describe('sign-in screen language', () => {
  it('shows the sign-in screen in French', async () => {
    await act(() => i18n.changeLanguage('fr'))
    render(<LoginForm />)
    expect(screen.getByRole('heading', { name: 'Se connecter à Devotion' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: "Utiliser une clé d'accès" })).toBeInTheDocument()
    expect(document.documentElement.lang).toBe('fr')
  })

  it('switches to English from the picker and remembers it on this device', async () => {
    await act(() => i18n.changeLanguage('fr'))
    render(
      <>
        <LoginForm />
        <LanguagePicker />
      </>,
    )
    await act(async () => {
      fireEvent.change(screen.getByLabelText('Langue'), { target: { value: 'en' } })
    })
    expect(await screen.findByRole('heading', { name: 'Log in to Devotion' })).toBeInTheDocument()
    expect(localStorage.getItem(LANGUAGE_STORAGE_KEY)).toBe('en')
    // Next visit, from a French browser: the choice wins.
    expect(detectLanguage(undefined, ['fr-FR'])).toBe('en')
  })
})
