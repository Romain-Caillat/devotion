import { describe, it, expect, vi, beforeEach } from 'vitest'
import { createPlateEditor } from 'platejs/react'

vi.mock('@/lib/api', () => ({
  getLinkedView: vi.fn(),
  copyLinkedView: vi.fn(),
}))

import { copyLinkedView, getLinkedView } from '@/lib/api'
import { LinkedViewPlugin } from './plugins/linked-view-kit'
import { PENDING_KEY } from './linked-view-copies'

// databases/embed-linked-views — a marker that lands where its view
// does not belong gets its own copy; one inserted where it belongs is
// left as is.

function viewIn(pageId: string) {
  return { view: { id: 'lv-1', parentId: pageId } as never, source: {} as never }
}

function editorOn(hostPageId: string, value: unknown[] = [{ type: 'p', children: [{ text: '' }] }]) {
  const editor = createPlateEditor({ plugins: [LinkedViewPlugin], value: value as never })
  editor.setOption(LinkedViewPlugin, 'hostPageId', hostPageId)
  return editor
}

const marker = (id: string) => ({ type: 'linked_view', linkedViewId: id, children: [{ text: '' }] })

function markers(editor: ReturnType<typeof editorOn>) {
  return (editor.children as Array<Record<string, unknown>>).filter((n) => n.type === 'linked_view')
}

beforeEach(() => {
  vi.mocked(getLinkedView).mockReset()
  vi.mocked(copyLinkedView).mockReset()
  vi.mocked(copyLinkedView).mockResolvedValue({ id: 'lv-copy' } as never)
})

describe('linked view markers on insertion', () => {
  it('a view pasted from another page gets its own copy here', async () => {
    vi.mocked(getLinkedView).mockResolvedValue(viewIn('page-a'))
    const editor = editorOn('page-b')
    editor.tf.insertFragment([marker('lv-1')] as never)
    await vi.waitFor(() => expect(markers(editor)[0]?.linkedViewId).toBe('lv-copy'))
    expect(copyLinkedView).toHaveBeenCalledWith('lv-1', 'page-b')
    expect(markers(editor)[0]).not.toHaveProperty(PENDING_KEY)
  })

  it('a view inserted into its own page stays itself', async () => {
    vi.mocked(getLinkedView).mockResolvedValue(viewIn('page-a'))
    const editor = editorOn('page-a')
    editor.tf.insertNodes(marker('lv-1') as never)
    await vi.waitFor(() => expect(markers(editor)[0]).not.toHaveProperty(PENDING_KEY))
    expect(markers(editor)[0].linkedViewId).toBe('lv-1')
    expect(copyLinkedView).not.toHaveBeenCalled()
  })

  it('a duplicated marker gets its own view, the original keeps its own', async () => {
    vi.mocked(getLinkedView).mockResolvedValue(viewIn('page-a'))
    const editor = editorOn('page-a', [marker('lv-1'), { type: 'p', children: [{ text: '' }] }])
    editor.tf.insertNodes(marker('lv-1') as never, { at: [1] })
    await vi.waitFor(() => expect(copyLinkedView).toHaveBeenCalledWith('lv-1', 'page-a'))
    await vi.waitFor(() =>
      expect(markers(editor).map((n) => n.linkedViewId).sort()).toEqual(['lv-1', 'lv-copy']),
    )
    expect(markers(editor)[0].linkedViewId).toBe('lv-1')
  })

  it('a view the reader cannot see is left alone', async () => {
    vi.mocked(getLinkedView).mockRejectedValue(new Error('NOT_FOUND'))
    const editor = editorOn('page-b')
    editor.tf.insertNodes(marker('lv-1') as never)
    await vi.waitFor(() => expect(markers(editor)[0]).not.toHaveProperty(PENDING_KEY))
    expect(copyLinkedView).not.toHaveBeenCalled()
  })
})
