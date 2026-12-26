import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import type { Block } from '@/lib/types'
import { SearchPalette, type PaletteCommand } from './SearchPalette'
import { usePaletteCommands } from './usePaletteCommands'

vi.mock('@/lib/api', async (orig) => ({
  ...(await orig<typeof import('@/lib/api')>()),
  searchPages: vi.fn(),
}))
import { searchPages } from '@/lib/api'

afterEach(() => vi.clearAllMocks())

function block(id: string, title: string, over: Partial<Block> = {}): Block {
  return { id, type: 'page', parentId: null, properties: { title }, sortOrder: 0, ...over } as unknown as Block
}

const onSelectPage = vi.fn()
const onAsk = vi.fn()
const onClose = vi.fn()

function open(props: Partial<React.ComponentProps<typeof SearchPalette>> = {}) {
  render(<SearchPalette open onClose={onClose} onSelectPage={onSelectPage} onAsk={onAsk} {...props} />)
  return screen.getByRole('combobox')
}
const type = (input: HTMLElement, value: string) => fireEvent.change(input, { target: { value } })
const enter = (input: HTMLElement) => fireEvent.keyDown(input, { key: 'Enter' })

describe('SearchPalette', () => {
  it('opens a database by name with Enter, without waiting for the server', () => {
    vi.mocked(searchPages).mockReturnValue(new Promise(() => {}))
    const bills = block('db', 'Factures', { type: 'collection' })
    const input = open({ pages: [block('p', 'Vieilles factures'), bills] })
    type(input, 'fact')
    enter(input)
    expect(onSelectPage).toHaveBeenCalledExactlyOnceWith(bills)
    expect(onAsk).not.toHaveBeenCalled()
  })

  it('opens the page the server finds, never asks the assistant in its place', async () => {
    const row = block('row', 'EDF mars', { parentId: 'db' })
    vi.mocked(searchPages).mockResolvedValue([row])
    const input = open({ pages: [block('db', 'Factures', { type: 'collection' })] })
    type(input, 'edf')
    // Still searching: Enter has nothing to open, and asks nothing.
    enter(input)
    expect(onAsk).not.toHaveBeenCalled()
    expect(await screen.findByText('in Factures')).toBeInTheDocument()
    enter(input)
    expect(onSelectPage).toHaveBeenCalledExactlyOnceWith(row)
  })

  it('offers to ask what was typed once nothing is found', async () => {
    vi.mocked(searchPages).mockResolvedValue([])
    const input = open()
    type(input, 'late bills?')
    await screen.findByText('Ask: “late bills?”')
    enter(input)
    expect(onAsk).toHaveBeenCalledExactlyOnceWith('late bills?')
  })

  it('asks what was typed on the shortcut shown beside it, and only that', async () => {
    vi.mocked(searchPages).mockResolvedValue([])
    const shell = vi.fn()
    window.addEventListener('keydown', shell)
    const input = open()
    type(input, 'edf')
    fireEvent.keyDown(input, { key: 'K', ctrlKey: true, shiftKey: true })
    window.removeEventListener('keydown', shell)
    expect(onAsk).toHaveBeenCalledExactlyOnceWith('edf')
    expect(shell).not.toHaveBeenCalled()
  })

  it('gives Enter to a page found late over a command, unless a row was picked', async () => {
    const taxes = block('tax', 'Imports 2025')
    const run = vi.fn()
    const commands: PaletteCommand[] = ['Import', 'Import again'].map((label, i) => ({
      id: String(i), group: 'go', label, icon: () => null, run,
    })) as unknown as PaletteCommand[]
    vi.mocked(searchPages).mockResolvedValue([taxes])
    const input = open({ commands })
    type(input, 'imp')
    await screen.findByText('Imports 2025')
    enter(input)
    expect(onSelectPage).toHaveBeenCalledExactlyOnceWith(taxes)
    type(input, 'impo')
    fireEvent.keyDown(input, { key: 'ArrowDown' })
    await screen.findByText('Imports 2025')
    enter(input)
    expect(run).toHaveBeenCalledOnce()
    expect(onSelectPage).toHaveBeenCalledOnce()
  })

  it('finds the tree without accents, and says when the search failed', async () => {
    vi.mocked(searchPages).mockRejectedValue(new Error('down'))
    const input = open({ pages: [block('m', 'Réunion école')] })
    type(input, 'reunion')
    expect(screen.getByText('Réunion école')).toBeInTheDocument()
    expect(await screen.findByText(/did not answer/)).toBeInTheDocument()
  })

  it('drops the answer to words typed before', async () => {
    let answerOld!: (b: Block[]) => void
    vi.mocked(searchPages)
      .mockReturnValueOnce(new Promise((r) => (answerOld = r)))
      .mockResolvedValue([block('new', 'Beta')])
    const input = open()
    type(input, 'al')
    await waitFor(() => expect(searchPages).toHaveBeenCalledTimes(1))
    type(input, 'be')
    await screen.findByText('Beta')
    await act(async () => answerOld([block('old', 'Alpha')]))
    expect(screen.queryByText('Alpha')).toBeNull()
  })

  it('closes on Escape', () => {
    fireEvent.keyDown(open(), { key: 'Escape' })
    expect(onClose).toHaveBeenCalledOnce()
  })
})

describe('commands', () => {
  function Palette({ here, ownDevice = true, spies }: { here?: Block; ownDevice?: boolean; spies: Record<string, () => void> }) {
    const commands: PaletteCommand[] = usePaletteCommands({
      here,
      isFavorite: () => false,
      onToggleFavorite: spies.favorite,
      navigate: spies.navigate,
      onGoHome: spies.other,
      ownDevice,
      onCreatePage: spies.createPage,
      onCreateDatabase: spies.other,
      onCreateDashboard: spies.other,
      onCreateView: spies.other,
      onAddDocument: spies.other,
      onToggleSidebar: spies.other,
      sidebarCollapsed: false,
    })
    return (
      <SearchPalette open onClose={onClose} onSelectPage={onSelectPage} commands={commands} hereTitle="Home board" />
    )
  }
  function openWith(props: { here?: Block; ownDevice?: boolean } = {}) {
    vi.mocked(searchPages).mockResolvedValue([])
    const spies = { favorite: vi.fn(), navigate: vi.fn(), createPage: vi.fn(), other: vi.fn() }
    render(
      <MemoryRouter>
        <Palette {...props} spies={spies} />
      </MemoryRouter>,
    )
    return { spies, input: screen.getByRole('combobox') }
  }

  it('goes to a section of the settings by its name', () => {
    const { spies, input } = openWith()
    expect(screen.queryByText(/Settings ›/)).toBeNull()
    type(input, 'backup')
    enter(input)
    expect(spies.navigate).toHaveBeenCalledExactlyOnceWith('/settings#backups')
  })

  it('creates from a word of the language on screen', async () => {
    await act(() => i18n.changeLanguage('fr'))
    const { spies, input } = openWith()
    type(input, 'creer page')
    enter(input)
    expect(spies.createPage).toHaveBeenCalledOnce()
    type(input, 'new')
    expect(screen.getByText('Nouvelle base de données')).toBeInTheDocument()
    type(input, '?')
    expect(screen.queryByRole('option', { name: /Nouvelle/ })).toBeNull()
  })

  it('acts on what is open, the wall for a dashboard only', () => {
    const { spies } = openWith({ here: block('d', 'Home board', { type: 'dashboard' }) })
    expect(screen.getByText('On “Home board”')).toBeInTheDocument()
    fireEvent.click(screen.getByText('Open in wall mode'))
    expect(spies.navigate).toHaveBeenCalledWith('/wall/d')
    fireEvent.click(screen.getByText('Add to favorites'))
    expect(spies.favorite).toHaveBeenCalledWith('d')
  })

  it("leaves a person's mails and tasks out on a shared device", () => {
    openWith({ ownDevice: false, here: block('p', 'Note') })
    expect(screen.getByText('Calendar')).toBeInTheDocument()
    expect(screen.queryByText('Mail')).toBeNull()
    expect(screen.queryByText('Tasks')).toBeNull()
    expect(screen.queryByText('Open in wall mode')).toBeNull()
  })
})
