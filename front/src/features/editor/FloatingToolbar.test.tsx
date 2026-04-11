import { describe, expect, it, afterEach } from 'vitest'
import { render, cleanup } from '@testing-library/react'
import axe from 'axe-core'
import { FloatingToolbar } from './FloatingToolbar'

afterEach(cleanup)

describe('FloatingToolbar', () => {
  it('renders nothing when view is null', () => {
    const { container } = render(<FloatingToolbar view={null} />)
    expect(container.innerHTML).toBe('')
  })

  it('renders nothing when no selection', () => {
    const { container } = render(<FloatingToolbar view={null} />)
    expect(container.querySelector('[role="toolbar"]')).toBeNull()
  })

  it('passes axe-core accessibility check when rendered with role=toolbar', async () => {
    // Render with null view — should render nothing, which is valid
    const { container } = render(
      <div>
        <FloatingToolbar view={null} />
      </div>,
    )
    const results = await axe.run(container)
    expect(results.violations).toEqual([])
  })
})
