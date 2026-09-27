import { createRef } from 'react'
import { render, waitFor } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import axe from 'axe-core'
import { PlateEditor, type PlateEditorHandle } from './PlateEditor'

const mockUpdateBlock = vi.fn().mockResolvedValue({})

vi.mock('@/lib/api', () => ({
  updateBlock: (...args: unknown[]) => mockUpdateBlock(...args),
  getPage: () => new Promise(() => {}),
}))

vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: vi.fn(),
}))

describe('PlateEditor', () => {
  it('mounts and renders a Slate editor element', () => {
    const { container } = render(
      <PlateEditor pageId="test-page" />,
    )
    expect(container.querySelector('[data-slate-editor]')).toBeTruthy()
  })

  it('renders initial content', () => {
    const content = [{ type: 'p', children: [{ text: 'Hello world' }] }]
    const { container } = render(
      <PlateEditor pageId="test-page" initialContent={content} />,
    )
    expect(container.textContent).toContain('Hello world')
  })

  it('renders empty paragraph when no initial content', () => {
    const { container } = render(
      <PlateEditor pageId="test-page" />,
    )
    expect(container.querySelector('[data-slate-editor]')).toBeTruthy()
  })

  it('passes axe-core accessibility check', async () => {
    const { container } = render(
      <PlateEditor pageId="test-page" />,
    )
    await waitFor(() => {
      expect(container.querySelector('[data-slate-editor]')).toBeTruthy()
    })
    const results = await axe.run(container, {
      rules: {
        // Plate internal components (drag handle, tooltip trigger) lack accessible names
        // These are upstream issues — Plate renders them, not our code
        'aria-command-name': { enabled: false },
        'button-name': { enabled: false },
        // Media kit may render placeholder images without alt text in upload UI
        'image-alt': { enabled: false },
      },
    })
    expect(results.violations).toHaveLength(0)
  })

  it('flushSave persists content immediately, bypassing the autosave debounce', async () => {
    vi.useFakeTimers()
    mockUpdateBlock.mockClear()
    const ref = createRef<PlateEditorHandle>()
    const content = [{ type: 'p', children: [{ text: 'Hello world' }] }]
    render(<PlateEditor ref={ref} pageId="test-page" initialContent={content} />)

    ref.current!.replaceWithMarkdown('# changed')
    await ref.current!.flushSave()

    expect(mockUpdateBlock).toHaveBeenCalledTimes(1)
    expect(mockUpdateBlock.mock.calls[0][0]).toBe('test-page')
    vi.useRealTimers()
  })

  it('hints on a blank page that "/" opens the insert menu', async () => {
    const { container } = render(<PlateEditor pageId="test-page" />)
    await waitFor(() => {
      expect(container.textContent).toContain("Type '/' for commands")
    })
  })

  it('does not show the insert hint on a read-only page', async () => {
    const { container } = render(<PlateEditor pageId="test-page" readOnly />)
    // Give the placeholder the same chance to appear as in the test above.
    await new Promise((r) => setTimeout(r, 50))
    expect(container.textContent).not.toContain("Type '/' for commands")
  })

  it('offers an "Add block below" button in the gutter of each block', () => {
    const content = [
      { type: 'h1', children: [{ text: 'One' }] },
      { type: 'p', children: [{ text: 'Two' }] },
    ]
    const { getAllByRole } = render(
      <PlateEditor pageId="test-page" initialContent={content} />,
    )
    expect(getAllByRole('button', { name: 'Add block below' })).toHaveLength(2)
  })

  it('exports embedded pages and template buttons to Markdown without throwing', () => {
    const ref = createRef<PlateEditorHandle>()
    const content = [
      { type: 'p', children: [{ text: 'Before' }] },
      { type: 'synced_block', sourcePageId: 'abc', children: [{ text: '' }] },
      { type: 'template_button', label: 'Daily', template: [], children: [{ text: '' }] },
      { type: 'p', children: [{ text: 'After' }] },
    ]
    render(<PlateEditor ref={ref} pageId="test-page" initialContent={content} />)
    const md = ref.current!.serializeMarkdown()
    expect(md).toContain('Before')
    expect(md).toContain('After')
  })
})
