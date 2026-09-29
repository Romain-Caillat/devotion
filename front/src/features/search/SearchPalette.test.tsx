import { act, fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import type { Block } from '@/lib/types'
import { SearchPalette } from './SearchPalette'

vi.mock('@/lib/api', async (orig) => ({
  ...(await orig<typeof import('@/lib/api')>()),
  searchPages: vi.fn(),
}))
import { searchPages } from '@/lib/api'

function page(id: string, title: string): Block {
  return {
    id,
    type: 'page',
    parentId: null,
    properties: { title },
    sortOrder: 0,
  } as unknown as Block
}

function renderPalette() {
  return render(
    <SearchPalette
      open
      onClose={() => {}}
      onSelectPage={() => {}}
      onCreatePage={() => {}}
      onCreateDatabase={() => {}}
    />,
  )
}

// platform/translate-the-interface — the palette's behaviour depends on
// the language: the Create group answers to the displayed language's
// words (and still to English ones), and the result count is a plural.
describe('SearchPalette in French', () => {
  it('shows the Create group for a French create word, and still for an English one', async () => {
    vi.mocked(searchPages).mockResolvedValue([])
    await act(() => i18n.changeLanguage('fr'))
    renderPalette()
    const input = screen.getByPlaceholderText('Rechercher des pages…')

    fireEvent.change(input, { target: { value: 'nouvelle' } })
    expect(screen.getByText('Nouvelle page')).toBeInTheDocument()

    fireEvent.change(input, { target: { value: 'new' } })
    expect(screen.getByText('Nouvelle base de données')).toBeInTheDocument()

    fireEvent.change(input, { target: { value: 'factures' } })
    expect(screen.queryByText('Nouvelle page')).not.toBeInTheDocument()
  })

  it('counts results with the French plural', async () => {
    vi.mocked(searchPages).mockResolvedValue([page('a', 'Impôts'), page('b', 'Impôts 2025')])
    await act(() => i18n.changeLanguage('fr'))
    renderPalette()
    fireEvent.change(screen.getByPlaceholderText('Rechercher des pages…'), {
      target: { value: 'impôts' },
    })
    expect(await screen.findByText('2 résultats')).toBeInTheDocument()
  })
})

// intelligence/answer-questions — saved views left the sidebar: the
// palette finds them by title, and turns the typed text into a question.
describe('SearchPalette views and questions', () => {
  it('finds a saved view by title and offers to ask the typed text', async () => {
    vi.mocked(searchPages).mockResolvedValue([])
    await act(() => i18n.changeLanguage('en'))
    const onSelectPage = vi.fn()
    const onAsk = vi.fn()
    const view = { ...page('v1', 'Due soon'), type: 'global-view' } as Block
    render(
      <SearchPalette
        open
        onClose={() => {}}
        onSelectPage={onSelectPage}
        views={[view, { ...page('v2', 'Receipts'), type: 'global-view' } as Block]}
        onAsk={onAsk}
      />,
    )
    const input = screen.getByPlaceholderText('Search pages...')
    fireEvent.change(input, { target: { value: 'due' } })
    expect(screen.queryByText('Receipts')).not.toBeInTheDocument()
    fireEvent.click(screen.getByText('Due soon'))
    expect(onSelectPage).toHaveBeenCalledWith(view)

    fireEvent.change(input, { target: { value: 'late bills?' } })
    fireEvent.click(screen.getByText('Ask: “late bills?”'))
    expect(onAsk).toHaveBeenCalledWith('late bills?')
  })
})
