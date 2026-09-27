import { describe, expect, it } from 'vitest'
import { i18n } from '@/i18n'
import type { Block } from '@/lib/types'
import { displayViewName, filterOperatorLabel, propertyTypeLabel } from './labels'

function view(properties: Record<string, unknown>): Block {
  return {
    id: 'v1',
    type: 'collection-view',
    parentId: 'c1',
    sortOrder: 0,
    version: 1,
    properties,
    encryptionTier: 4,
    alive: true,
    createdBy: null,
    updatedBy: null,
    createdAt: '2026-09-27T00:00:00Z',
    updatedAt: '2026-09-27T00:00:00Z',
  } as Block
}

describe('database labels', () => {
  it('follow the language on screen', async () => {
    expect(propertyTypeLabel('multi-select')).toBe('Multi-select')
    expect(filterOperatorLabel('is_not_empty')).toBe('Is not empty')
    await i18n.changeLanguage('fr')
    expect(propertyTypeLabel('boolean')).toBe('Case à cocher')
    expect(filterOperatorLabel('is_not_empty')).toBe("N'est pas vide")
  })

  it("show the server's English default view name in French, and a typed name as typed", async () => {
    await i18n.changeLanguage('fr')
    expect(displayViewName(view({ viewType: 'table', name: 'Table' }))).toBe('Tableau')
    expect(displayViewName(view({ viewType: 'calendar' }))).toBe('Calendrier')
    expect(displayViewName(view({ viewType: 'table', name: 'Factures payées' }))).toBe(
      'Factures payées',
    )
    // "Table" typed on a Kanban view is the person's own name.
    expect(displayViewName(view({ viewType: 'kanban', name: 'Table' }))).toBe('Table')
  })
})
