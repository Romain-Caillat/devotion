import { describe, expect, it } from 'vitest'
import { render, screen } from '@testing-library/react'
import { TextWidgetBody } from './TextWidgetBody'
import type { WidgetLayoutEntry } from '@/lib/types'

function textEntry(markdown: string): WidgetLayoutEntry {
  return {
    id: 'w-text',
    type: 'text',
    dataSourceId: null,
    x: 0,
    y: 0,
    w: 2,
    h: 2,
    config: { markdown },
  }
}

describe('TextWidgetBody (Story 3.3)', () => {
  it('renders the empty-state copy when markdown is blank', () => {
    render(<TextWidgetBody entry={textEntry('')} />)
    expect(screen.getByText(/menu above/i)).toBeInTheDocument()
    expect(screen.getByText(/configure/i)).toBeInTheDocument()
  })

  it('renders headings as h1/h2/h3 with bold styling', () => {
    render(
      <TextWidgetBody
        entry={textEntry('# Big title\n\n## Section\n\n### Subsection')}
      />,
    )
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('Big title')
    expect(screen.getByRole('heading', { level: 2 })).toHaveTextContent('Section')
    expect(screen.getByRole('heading', { level: 3 })).toHaveTextContent('Subsection')
  })

  it('round-trips bold markdown to a <strong>', () => {
    render(<TextWidgetBody entry={textEntry('Hello **world**')} />)
    const strong = screen.getByText('world')
    expect(strong.tagName).toBe('STRONG')
  })

  it('round-trips a link to an <a> with the right href and rel', () => {
    render(<TextWidgetBody entry={textEntry('See [docs](https://example.com)')} />)
    const link = screen.getByRole('link', { name: 'docs' }) as HTMLAnchorElement
    expect(link.href).toBe('https://example.com/')
    expect(link.target).toBe('_blank')
    expect(link.rel).toBe('noreferrer noopener')
  })

  it('strips javascript: URLs (renders as plain text, no <a>)', () => {
    render(
      <TextWidgetBody
        entry={textEntry('Be careful: [hack](javascript:alert(1))')}
      />,
    )
    expect(screen.queryByRole('link')).toBeNull()
    // The link text is preserved as plain text.
    expect(screen.getByText(/hack/i)).toBeInTheDocument()
  })

  // These lines used to loop forever and freeze the tab.
  it.each(['#tag', '#### Sub', '#', '##Title', '#42 call'])(
    'shows %s as text, even right after a paragraph',
    (line) => {
      render(<TextWidgetBody entry={textEntry(`Hello\n${line}\nBye`)} />)
      expect(screen.getByText('Hello')).toBeInTheDocument()
      expect(screen.getByText(`${line} Bye`)).toBeInTheDocument()
      expect(screen.queryByRole('heading')).toBeNull()
    },
  )
})
