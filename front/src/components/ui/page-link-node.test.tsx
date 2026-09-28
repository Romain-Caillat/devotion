import { render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { getBlocksByIds } from '@/lib/api'
import { resetReadableBlocks } from '@/lib/readableBlocks'
import { i18n } from '@/i18n'
import { PageLinkElement } from './page-link-node'
import { MentionElement } from './mention-node'

vi.mock('@/lib/api', () => ({
  getBlocksByIds: vi.fn(),
}))

// Same stub as database-view-node.test: the nodes are presentational
// shells, no Slate editor needed.
vi.mock('platejs/react', () => ({
  PlateElement: ({ children, as: As = 'div' }: { children: React.ReactNode; as?: 'div' | 'span' }) => (
    <As data-testid="plate-element">{children}</As>
  ),
  useSelected: () => false,
  useFocused: () => false,
  useReadOnly: () => true,
}))

const readable = {
  id: 'page-ok',
  type: 'page',
  parentId: null,
  sortOrder: 0,
  version: 1,
  properties: { title: 'Current title' },
  encryptionTier: 4,
  alive: true,
  createdBy: null,
  updatedBy: null,
  createdAt: '2026-01-01T00:00:00Z',
  updatedAt: '2026-01-01T00:00:00Z',
}

function pageLink(pageId: string, title: string) {
  return render(
    <PageLinkElement
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      {...({ element: { type: 'page_link', pageId, title, children: [{ text: '' }] }, children: null } as any)}
    />,
  )
}

function mention(key: string, value: string) {
  return render(
    <MentionElement
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      {...({ element: { type: 'mention', key, value, children: [{ text: '' }] }, children: null, attributes: {} } as any)}
    />,
  )
}

describe('links to other pages (access/hide-inaccessible-objects)', () => {
  beforeEach(() => {
    resetReadableBlocks()
    vi.mocked(getBlocksByIds).mockReset()
    // The server drops what the viewer cannot read.
    vi.mocked(getBlocksByIds).mockImplementation(async (ids: string[]) =>
      ids.includes('page-ok') ? [readable as never] : [],
    )
  })

  it('a page link shows the page current title when readable', async () => {
    pageLink('page-ok', 'Stale title')
    await waitFor(() => expect(screen.getByText('Current title')).toBeInTheDocument())
    expect(screen.queryByText('Stale title')).not.toBeInTheDocument()
  })

  it('a link to an untitled page says so in the reader language, never its stored title', async () => {
    await i18n.changeLanguage('fr')
    try {
      vi.mocked(getBlocksByIds).mockImplementation(async () => [
        { ...readable, id: 'page-blank', properties: { title: '' } } as never,
      ])
      pageLink('page-blank', 'Untitled')
      await waitFor(() => expect(screen.getByText('Sans titre')).toBeInTheDocument())
      expect(screen.queryByText('Untitled')).not.toBeInTheDocument()
    } finally {
      await i18n.changeLanguage('en')
    }
  })

  it('a page link to an unreadable page renders nothing, not even its stored title', async () => {
    pageLink('page-hidden', 'Secret plans')
    await waitFor(() => expect(getBlocksByIds).toHaveBeenCalled())
    await new Promise((r) => setTimeout(r, 0))
    expect(screen.queryByText('Secret plans')).not.toBeInTheDocument()
    expect(screen.queryByRole('link')).not.toBeInTheDocument()
  })

  it('a mention of an unreadable page renders nothing', async () => {
    mention('page-hidden', 'Secret plans')
    await waitFor(() => expect(getBlocksByIds).toHaveBeenCalled())
    await new Promise((r) => setTimeout(r, 0))
    expect(screen.queryByText(/Secret plans/)).not.toBeInTheDocument()
  })

  it('a mention of a readable page shows its current title', async () => {
    mention('page-ok', 'Stale title')
    await waitFor(() => expect(screen.getByText(/Current title/)).toBeInTheDocument())
  })

  it('batches every id into one round-trip', async () => {
    pageLink('page-ok', 'a')
    mention('page-hidden', 'b')
    await waitFor(() => expect(getBlocksByIds).toHaveBeenCalledTimes(1))
    expect(vi.mocked(getBlocksByIds).mock.calls[0][0].sort()).toEqual(['page-hidden', 'page-ok'])
  })
})
