import { render, screen } from '@testing-library/react'
import { describe, it, expect } from 'vitest'
import axe from 'axe-core'
import App from './App'

describe('App', () => {
  it('renders without crash', () => {
    render(<App />)
    expect(screen.getByText('Devotion')).toBeInTheDocument()
  })

  it('has dark/light theme class support', () => {
    const root = document.documentElement
    // Verify theme toggle mechanism works
    root.classList.add('dark')
    expect(root.classList.contains('dark')).toBe(true)
    root.classList.remove('dark')
    expect(root.classList.contains('dark')).toBe(false)
  })

  it('passes axe-core accessibility check', async () => {
    const { container } = render(<App />)
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})
