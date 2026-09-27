import { describe, it, expect, vi } from 'vitest'
import { i18n } from '@/i18n'
import { localizeSlashGroups } from './slash-node'

// Labels in the language on screen (English in tests).
const slashGroups = () => localizeSlashGroups(i18n.getFixedT(null, 'editor'))
const groups = slashGroups()
import { defaultFilter } from './inline-combobox'

describe('slash menu — Database item', () => {
  it('is listed in the Pages group next to New sub-page and Link to page', () => {
    const pagesGroup = groups.find((g) => g.id === 'pages')
    const labels = pagesGroup?.items.map((i) => i.label)
    expect(labels).toEqual(['New sub-page', 'Database', 'Linked view', 'Link to page'])
  })

  it('dispatches devotion:create-database with the editor on select', () => {
    const item = groups.find((g) => g.id === 'pages')!.items.find((i) => i.label === 'Database')!
    const listener = vi.fn()
    window.addEventListener('devotion:create-database', listener)

    const fakeEditor = { fake: true }
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    item.onSelect!(fakeEditor as any, item.value)

    expect(listener).toHaveBeenCalledTimes(1)
    const event = listener.mock.calls[0][0] as CustomEvent
    expect(event.detail.editor).toBe(fakeEditor)

    window.removeEventListener('devotion:create-database', listener)
  })
})

describe('slash menu — search', () => {
  const allItems = groups.flatMap(({ group, items }) =>
    items.map((item) => ({ ...item, group })),
  )
  const search = (query: string) =>
    allItems
      .filter((item) => defaultFilter(item, query))
      .map((item) => item.label)

  it.each([
    ['titre', 'Heading 1'],
    ['heading', 'Heading 1'],
    ['image', 'Image'],
    ['photo', 'Image'],
    ['tableau', 'Table'],
    ['table', 'Table'],
    ['video', 'Video'],
    ['vidéo', 'Video'],
    ['liste', 'Bulleted list'],
    ['tache', 'To-do list'],
    ['citation', 'Blockquote'],
    ['séparateur', 'Divider'],
    ['sommaire', 'Table of Contents'],
    ['fichier', 'File'],
    ['base de données', 'Database'],
    ['sous-page', 'New sub-page'],
    ['synchro', 'Embedded page'],
    ['intégrée', 'Embedded page'],
    ['modèle', 'Template button'],
    ['template', 'Template button'],
    ['vue liée', 'Linked view'],
    ['linked', 'Linked view'],
  ])('"%s" finds %s', (query, label) => {
    expect(search(query)).toContain(label)
  })

  it('"titre 2" narrows to Heading 2', () => {
    expect(search('titre 2')).toEqual(['Heading 2'])
  })

  it('searches the French labels when the interface is in French', async () => {
    await i18n.changeLanguage('fr')
    const frItems = slashGroups().flatMap(({ group, items }) =>
      items.map((item) => ({ ...item, group })),
    )
    const labels = (q: string) =>
      frItems.filter((item) => defaultFilter(item, q)).map((item) => item.label)
    expect(labels('titre 1')).toEqual(['Titre 1'])
    expect(labels('encadré')).toContain('Encadré')
    // English words stay findable in French.
    expect(labels('heading')).toContain('Titre 1')
  })
})

describe('slash menu — every built block type is reachable', () => {
  const openPicker = (value: string) => {
    vi.useFakeTimers()
    const item = groups.flatMap((g) => g.items).find((i) => i.value === value)!
    const listener = vi.fn()
    window.addEventListener('devotion:link-to-page', listener)
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    item.onSelect({} as any, item.value)
    vi.runAllTimers()
    window.removeEventListener('devotion:link-to-page', listener)
    vi.useRealTimers()
    expect(listener).toHaveBeenCalledTimes(1)
    return (listener.mock.calls[0][0] as CustomEvent).detail
  }

  it('offers the embedded page and the template button', () => {
    const values = groups.flatMap((g) => g.items.map((i) => i.value))
    expect(values).toContain('embedded_page')
    expect(values).toContain('template_button')
  })

  it('embedded page opens the page picker in embed mode', () => {
    expect(openPicker('embedded_page').kind).toBe('embedded_page')
  })

  it('link to page keeps opening the picker in link mode', () => {
    expect(openPicker('link_to_page').kind).toBe('page_link')
  })
})
