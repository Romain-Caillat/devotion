import { describe, it, expect, vi } from 'vitest'
import { groups } from './slash-node'

describe('slash menu — Database item', () => {
  it('is listed in the Pages group next to New sub-page and Link to page', () => {
    const pagesGroup = groups.find((g) => g.group === 'Pages')
    const labels = pagesGroup?.items.map((i) => i.label)
    expect(labels).toEqual(['New sub-page', 'Database', 'Link to page'])
  })

  it('dispatches devotion:create-database with the editor on select', () => {
    const item = groups.find((g) => g.group === 'Pages')!.items.find((i) => i.label === 'Database')!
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
