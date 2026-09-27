import { afterEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { i18n } from '@/i18n'
import { LANGUAGE_STORAGE_KEY } from '@/i18n/config'

const setAccountLanguage = vi.fn()
vi.mock('@/lib/api', () => ({ setAccountLanguage: (l: string) => setAccountLanguage(l) }))

import { LanguagePicker } from './LanguagePicker'

// polish-errors-lang — in Settings the choice is kept on the account,
// so it follows the person; on the sign-in screens only on the device.
describe('LanguagePicker', () => {
  afterEach(async () => {
    setAccountLanguage.mockReset()
    localStorage.removeItem(LANGUAGE_STORAGE_KEY)
    await act(() => i18n.changeLanguage('en'))
  })

  it('writes the choice to the account from Settings', async () => {
    setAccountLanguage.mockResolvedValue({ language: 'fr' })
    render(<LanguagePicker saveToAccount />)
    await act(async () => {
      fireEvent.change(screen.getByLabelText('Language'), { target: { value: 'fr' } })
    })
    expect(setAccountLanguage).toHaveBeenCalledWith('fr')
    expect(localStorage.getItem(LANGUAGE_STORAGE_KEY)).toBe('fr')
  })

  it('keeps it on this device only before sign-in', async () => {
    render(<LanguagePicker />)
    await act(async () => {
      fireEvent.change(screen.getByLabelText('Language'), { target: { value: 'fr' } })
    })
    expect(setAccountLanguage).not.toHaveBeenCalled()
    expect(localStorage.getItem(LANGUAGE_STORAGE_KEY)).toBe('fr')
  })
})
