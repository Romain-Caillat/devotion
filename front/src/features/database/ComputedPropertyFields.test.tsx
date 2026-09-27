import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import { FormulaField } from './ComputedPropertyFields'

describe('FormulaField help', () => {
  it('keeps the formula syntax as code inside the translated sentences', async () => {
    await i18n.changeLanguage('fr')
    const { container } = render(<FormulaField value="" onChange={vi.fn()} />)
    expect(screen.getByText('Aide sur les formules')).toBeInTheDocument()
    const codes = Array.from(container.querySelectorAll('code')).map((c) => c.textContent)
    expect(codes).toContain('prop("Nom")')
    expect(codes).toContain('== != < > && || !')
    expect(codes).toContain('if prop("Fait") { 0 } else { 1 }')
  })
})
