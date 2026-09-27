import { describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'

import { emptyViewConfig, type Property, type ViewConfig } from '@/lib/types'
import { PropertyEditor } from './PropertyEditor'
import { ColumnHeaderMenu } from './ColumnHeaderMenu'

vi.mock('@/lib/api', () => ({
  addProperty: vi.fn(),
  updatePropertyTags: vi.fn(),
  updatePropertyOptions: vi.fn(),
  updatePropertyCalculation: vi.fn(),
  getIncomingRelations: vi.fn().mockResolvedValue([]),
  listPageTree: vi.fn().mockResolvedValue([]),
}))

const schema: Property[] = [
  { name: 'Title', type: 'text' },
  { name: 'Due', type: 'date' },
]

function renderHeader(property: Property, canHide: boolean, config: ViewConfig = emptyViewConfig()) {
  const onConfigChange = vi.fn()
  render(
    <PropertyEditor
      collectionId="c1"
      existingSchema={schema}
      onPropertyAdded={vi.fn()}
      editingProperty={property}
      headerMenu={
        <ColumnHeaderMenu
          property={property}
          config={config}
          onConfigChange={onConfigChange}
          canHide={canHide}
        />
      }
    />,
  )
  return { onConfigChange, header: screen.getByRole('button', { name: `Edit property ${property.name}` }) }
}

describe('table column header menu (platform/unify-item-menus)', () => {
  it('a click still opens the property editor directly', async () => {
    const { header } = renderHeader(schema[1], true)
    fireEvent.click(header)
    expect(await screen.findByRole('dialog', { name: 'Edit property' })).toBeInTheDocument()
    expect(screen.queryByRole('menu')).toBeNull()
  })

  it('right-click opens the menu; Sort replaces the view sorts with this column', async () => {
    const config = { ...emptyViewConfig(), sorts: [{ property: 'Title', direction: 'asc' as const }] }
    const { header, onConfigChange } = renderHeader(schema[1], true, config)
    fireEvent.contextMenu(header)
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Sort descending' }))
    expect(onConfigChange).toHaveBeenCalledWith({
      ...config,
      sorts: [{ property: 'Due', direction: 'desc' }],
    })
  })

  it('Hide adds the column to the hidden list of the view', async () => {
    const { header, onConfigChange } = renderHeader(schema[1], true)
    fireEvent.contextMenu(header)
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Hide in this view' }))
    expect(onConfigChange).toHaveBeenCalledWith({ ...emptyViewConfig(), hiddenProperties: ['Due'] })
  })

  it('the title column cannot be hidden', async () => {
    const { header } = renderHeader(schema[0], false)
    fireEvent.contextMenu(header)
    expect(await screen.findByRole('menuitem', { name: 'Sort ascending' })).toBeInTheDocument()
    expect(screen.queryByRole('menuitem', { name: 'Hide in this view' })).toBeNull()
  })

  it('Edit property from the menu (opened with Shift+F10) opens the editor', async () => {
    const { header } = renderHeader(schema[1], true)
    header.focus()
    fireEvent.keyDown(header, { key: 'F10', shiftKey: true })
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Edit property' }))
    expect(await screen.findByRole('dialog', { name: 'Edit property' })).toBeInTheDocument()
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
  })
})
