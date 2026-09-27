import { render, screen, fireEvent, waitFor, within } from '@testing-library/react'
import { describe, it, expect, vi, beforeEach } from 'vitest'

import { act } from 'react'
import { PlateEditor } from '@/features/editor/PlateEditor'
import { getEffectiveRoleOnBlock } from '@/lib/api'
import { useBlockChangeSubscription } from '@/lib/useBlockChangeSubscription'

const pages: Record<string, { title: string; content: unknown[] }> = {}
const roles: Record<string, string> = {}

vi.mock('@/lib/api', () => {
  class ApiError extends Error {
    status: number
    code: string
    constructor(message: string, code: string, status: number) {
      super(message)
      this.code = code
      this.status = status
    }
  }
  return {
    ApiError,
    updateBlock: vi.fn().mockResolvedValue({}),
    getPage: vi.fn(async (id: string) => {
      const p = pages[id]
      if (!p) throw new ApiError('not found', 'NOT_FOUND', 404)
      return {
        id,
        type: 'page',
        parentId: null,
        sortOrder: 0,
        version: 1,
        properties: { title: p.title, content: p.content },
        alive: true,
      }
    }),
    getEffectiveRoleOnBlock: vi.fn(async (id: string) => roles[id] ?? 'none'),
  }
})

vi.mock('@/lib/useBlockChangeSubscription', () => ({
  useBlockChangeSubscription: vi.fn(),
}))

const embed = (id: string, extra: Record<string, unknown> = {}) => ({
  type: 'synced_block',
  sourcePageId: id,
  children: [{ text: '' }],
  ...extra,
})

function para(text: string) {
  return { type: 'p', children: [{ text }] }
}

function renderHost(content: unknown[], opts: { readOnly?: boolean } = {}) {
  return render(
    <PlateEditor pageId="host" readOnly={opts.readOnly} initialContent={content as never} />,
  )
}

/** The server says `id` changed, to every embed listening. */
function announceUpdate(id: string) {
  const listeners = vi.mocked(useBlockChangeSubscription).mock.calls.map((c) => c[0])
  act(() => {
    for (const listener of new Set(listeners)) {
      listener({ id, eventType: 'UPDATE', blockType: 'page', parentId: null, collectionId: null })
    }
  })
}

function embeddedBody(title: string) {
  return screen.findByRole('region', { name: `Content of the embedded page ${title}` })
}

beforeEach(() => {
  vi.mocked(useBlockChangeSubscription).mockClear()
  vi.mocked(getEffectiveRoleOnBlock).mockImplementation(async (id: string) => (roles[id] ?? 'none') as never)
  for (const k of Object.keys(pages)) delete pages[k]
  for (const k of Object.keys(roles)) delete roles[k]
  pages.host = { title: 'Host', content: [] }
  pages.target = { title: 'Target', content: [para('Target body')] }
})

describe('Embedded page', () => {
  it('shows the target page body, editable, to someone who may edit it', async () => {
    roles.target = 'editor'
    renderHost([para('Before'), embed('target')])
    const body = await embeddedBody('Target')
    expect(await within(body).findByText('Target body')).toBeInTheDocument()
    const nested = body.querySelector('[data-slate-editor]')!
    expect(nested.getAttribute('contenteditable')).toBe('true')
    expect(screen.queryByText('Read only')).toBeNull()
  })

  it('is read-only for someone who may only read the target', async () => {
    roles.target = 'viewer'
    renderHost([embed('target')])
    const body = await embeddedBody('Target')
    await within(body).findByText('Target body')
    expect(body.querySelector('[data-slate-editor]')!.getAttribute('contenteditable')).toBe('false')
    expect(screen.getByText('Read only')).toBeInTheDocument()
  })

  it('is read-only on a read-only surface whatever the role', async () => {
    roles.target = 'owner'
    renderHost([embed('target')], { readOnly: true })
    const body = await embeddedBody('Target')
    await within(body).findByText('Target body')
    expect(body.querySelector('[data-slate-editor]')!.getAttribute('contenteditable')).toBe('false')
  })

  it('renders nothing at all when the target cannot be read', async () => {
    renderHost([para('Before'), embed('secret')])
    expect(await screen.findByTestId('absent-embedded-page')).toBeInTheDocument()
    expect(screen.queryByRole('region')).toBeNull()
    expect(screen.queryByRole('button', { name: /Open/ })).toBeNull()
  })

  it('does not show a page inside itself', async () => {
    pages.host.content = [embed('host')]
    renderHost([embed('host')])
    expect(await screen.findByText(/already shown around this block/)).toBeInTheDocument()
    expect(screen.queryByRole('region')).toBeNull()
    expect(screen.getAllByRole('button', { name: /Open/ }).length).toBeGreaterThan(0)
  })

  it('shows a page embedded two levels down as a link only', async () => {
    roles.target = 'editor'
    pages.inner = { title: 'Inner', content: [para('Inner body')] }
    pages.target.content = [para('Target body'), embed('inner')]
    renderHost([embed('target')])
    const body = await embeddedBody('Target')
    expect(await within(body).findByText(/embedded in an embedded page/)).toBeInTheDocument()
    expect(screen.queryByText('Inner body')).toBeNull()
  })

  it('an existing synced block of a looping page (A in B in A) is cut at the second level', async () => {
    roles.target = 'editor'
    pages.target.content = [para('Target body'), embed('host')]
    renderHost([embed('target')])
    const body = await embeddedBody('Target')
    expect(await within(body).findByText(/already shown around this block/)).toBeInTheDocument()
  })

  it('collapses to its title bar and expands back', async () => {
    roles.target = 'editor'
    renderHost([embed('target')])
    await embeddedBody('Target')
    fireEvent.click(screen.getByRole('button', { name: 'Collapse' }))
    await waitFor(() => expect(screen.queryByRole('region')).toBeNull())
    expect(screen.getByRole('button', { name: 'Target' })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Expand' }))
    expect(await embeddedBody('Target')).toBeInTheDocument()
  })

  it('opens the target page', async () => {
    roles.target = 'viewer'
    renderHost([embed('target')])
    await embeddedBody('Target')
    const listener = vi.fn()
    window.addEventListener('devotion:navigate-page', listener)
    fireEvent.click(screen.getByRole('button', { name: 'Open' }))
    window.removeEventListener('devotion:navigate-page', listener)
    expect((listener.mock.calls[0][0] as CustomEvent).detail).toEqual({ pageId: 'target' })
  })

  it('is removed from the page through its menu', async () => {
    roles.target = 'viewer'
    renderHost([para('Before'), embed('target')])
    await embeddedBody('Target')
    fireEvent.contextMenu(screen.getByLabelText('Embedded page: Target'))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Remove' }))
    await waitFor(() => expect(screen.queryByTestId('embedded-page')).toBeNull())
    expect(screen.getByText('Before')).toBeInTheDocument()
  })

  it('offers no page change nor removal on a read-only surface', async () => {
    roles.target = 'viewer'
    renderHost([embed('target')], { readOnly: true })
    await embeddedBody('Target')
    fireEvent.contextMenu(screen.getByLabelText('Embedded page: Target'))
    expect(await screen.findByRole('menuitem', { name: 'Open' })).toBeInTheDocument()
    expect(screen.queryByRole('menuitem', { name: 'Remove' })).toBeNull()
    expect(screen.queryByRole('menuitem', { name: 'Change page' })).toBeNull()
  })

  it('changing the page shows the newly picked one', async () => {
    roles.target = 'viewer'
    pages.other = { title: 'Other', content: [para('Other body')] }
    renderHost([embed('target')])
    await embeddedBody('Target')
    const listener = vi.fn()
    window.addEventListener('devotion:link-to-page', listener)
    fireEvent.contextMenu(screen.getByLabelText('Embedded page: Target'))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Change page' }))
    window.removeEventListener('devotion:link-to-page', listener)
    const detail = (listener.mock.calls[0][0] as CustomEvent).detail
    expect(detail.kind).toBe('embedded_page')
    detail.onPick({ id: 'other' })
    expect(await screen.findByText('Other body')).toBeInTheDocument()
    expect(screen.queryByText('Target body')).toBeNull()
  })
  it('stays editable while the target is saved, even if a rights check fails', async () => {
    roles.target = 'editor'
    renderHost([embed('target')])
    const body = await embeddedBody('Target')
    await within(body).findByText('Target body')
    vi.mocked(getEffectiveRoleOnBlock).mockRejectedValue(new Error('offline'))
    pages.target.title = 'Target renamed'
    announceUpdate('target')
    const renamed = await embeddedBody('Target renamed')
    expect(renamed.querySelector('[data-slate-editor]')!.getAttribute('contenteditable')).toBe('true')
  })

  it('a read-only body shows what was changed elsewhere', async () => {
    roles.target = 'viewer'
    renderHost([embed('target')])
    const body = await embeddedBody('Target')
    await within(body).findByText('Target body')
    pages.target.content = [para('Changed elsewhere')]
    announceUpdate('target')
    expect(await screen.findByText('Changed elsewhere')).toBeInTheDocument()
  })
})
