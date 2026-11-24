import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { describe, expect, it, vi, beforeEach } from 'vitest'
import { Toaster } from 'sonner'
import { ShareDialog } from './ShareDialog'
import type { PermissionTuple } from '@/lib/types'

vi.mock('@/lib/api', async (importOriginal) => ({
  ...(({ ApiError, tooManyAttemptsMessage }) => ({ ApiError, tooManyAttemptsMessage }))(
    await importOriginal<typeof import('@/lib/api')>(),
  ),
  grantPermission: vi.fn().mockResolvedValue({ id: 'tuple-1' }),
  revokePermission: vi.fn().mockResolvedValue(undefined),
  createHouseholdGroup: vi.fn().mockResolvedValue({ id: 'group-foyer', name: 'foyer' }),
  listUsers: vi.fn().mockResolvedValue([{ id: 'user-alice', email: 'alice@example.test' }]),
  listPermissionsByObjectGql: vi.fn().mockResolvedValue([]),
  createShareLink: vi
    .fn()
    .mockResolvedValue({ id: 'link-1', url: 'http://localhost:3334/share/raw-tok', expiresAt: '2026-06-01T10:00:00Z' }),
  listShareLinks: vi.fn().mockResolvedValue([]),
  revokeShareLink: vi.fn().mockResolvedValue(undefined),
  getAgentAccess: vi.fn().mockResolvedValue({
    subjects: [
      { id: 'agent-local', channel: 'local' },
      { id: 'agent-mobile', channel: 'mobile' },
    ],
    shared: [],
  }),
}))

import {
  createHouseholdGroup,
  createShareLink,
  grantPermission,
  listPermissionsByObjectGql,
  listShareLinks,
  revokePermission,
  revokeShareLink,
} from '@/lib/api'
import type { ShareLink } from '@/lib/types'
import { resetAgentAccess } from '@/features/agents/agentAccess'

const OBJECT_ID = '00000000-0000-0000-0000-000000000001'

beforeEach(() => {
  vi.clearAllMocks()
  resetAgentAccess()
  vi.mocked(listPermissionsByObjectGql).mockResolvedValue([])
  vi.mocked(listShareLinks).mockResolvedValue([])
  vi.mocked(createShareLink).mockResolvedValue({
    id: 'link-1',
    url: 'http://localhost:3334/share/raw-tok',
    expiresAt: '2026-06-01T10:00:00Z',
  })
})

function Harness({ initialData }: { initialData?: PermissionTuple[] } = {}) {
  if (initialData) {
    vi.mocked(listPermissionsByObjectGql).mockResolvedValue(initialData)
  }
  return (
    <>
      <ShareDialog
        open
        onOpenChange={() => {}}
        objectId={OBJECT_ID}
        objectKindLabel="page"
      />
      <Toaster />
    </>
  )
}

describe('ShareDialog', () => {
  it('renders the three sections incl. the live link generator', async () => {
    render(<Harness />)
    expect(screen.getByText('Share with household')).toBeInTheDocument()
    expect(screen.getByText('Add people')).toBeInTheDocument()
    expect(screen.getByText('Share via link')).toBeInTheDocument()
    expect(screen.getByTestId('share-link-section')).toBeInTheDocument()
    expect(screen.getByTestId('share-generate-link-button')).toBeInTheDocument()
    // The Story 4.3 placeholder is gone.
    expect(screen.queryByTestId('share-link-placeholder')).not.toBeInTheDocument()
  })

  it('household button calls createHouseholdGroup then grantPermission', async () => {
    render(<Harness />)
    fireEvent.click(screen.getByTestId('share-household-button'))
    await waitFor(() => {
      expect(createHouseholdGroup).toHaveBeenCalled()
      expect(grantPermission).toHaveBeenCalledWith(
        expect.objectContaining({
          objectId: OBJECT_ID,
          relation: 'editor',
          subjectType: 'group',
          subjectId: 'group-foyer',
        }),
      )
    })
  })

  it('shows empty state when access list is empty', async () => {
    render(<Harness initialData={[]} />)
    await waitFor(() => {
      expect(screen.getByTestId('share-access-empty')).toBeInTheDocument()
    })
  })

  it('renders existing tuples with role badge', async () => {
    const tuples: PermissionTuple[] = [
      {
        id: 't-1',
        relation: 'editor',
        subjectType: 'user',
        subjectId: 'u-1',
        subjectLabel: 'bob@example.test',
        grantedBy: null,
        createdAt: '2026-05-12T10:00:00Z',
      },
    ]
    render(<Harness initialData={tuples} />)
    await waitFor(() => {
      expect(screen.getByText('bob@example.test')).toBeInTheDocument()
    })
    expect(screen.getByTestId('role-badge')).toHaveAttribute('data-relation', 'editor')
  })

  it('revoke flow opens confirm dialog then calls revokePermission', async () => {
    const tuples: PermissionTuple[] = [
      {
        id: 't-1',
        relation: 'editor',
        subjectType: 'user',
        subjectId: 'u-1',
        subjectLabel: 'bob@example.test',
        grantedBy: null,
        createdAt: '2026-05-12T10:00:00Z',
      },
    ]
    render(<Harness initialData={tuples} />)
    await waitFor(() => {
      expect(screen.getByText('bob@example.test')).toBeInTheDocument()
    })
    fireEvent.click(screen.getByTestId('share-revoke-t-1'))
    await waitFor(() => {
      expect(screen.getByTestId('share-revoke-confirm')).toBeInTheDocument()
    })
    expect(screen.getByText(/will lose Editor access/)).toBeInTheDocument()
    expect(screen.getByText(/Cascade:/)).toBeInTheDocument()
    fireEvent.click(screen.getByTestId('share-revoke-confirm-action'))
    await waitFor(() => {
      expect(revokePermission).toHaveBeenCalledWith('t-1')
    })
  })

  it('surfaces error state with retry button', async () => {
    vi.mocked(listPermissionsByObjectGql).mockRejectedValueOnce(new Error('boom'))
    render(<Harness />)
    await waitFor(() => {
      expect(screen.getByTestId('share-access-error')).toBeInTheDocument()
    })
    expect(screen.getByRole('button', { name: /Retry/ })).toBeInTheDocument()
  })

  // ---------- Story 4.4 — Link section ----------

  it('link section generates a link and shows the URL', async () => {
    render(<Harness />)
    fireEvent.click(screen.getByTestId('share-generate-link-button'))
    await waitFor(() => {
      expect(createShareLink).toHaveBeenCalledWith(
        expect.objectContaining({ objectId: OBJECT_ID, expiresInSeconds: 172800 }),
      )
    })
    const input = (await screen.findByLabelText('Sharing link')) as HTMLInputElement
    expect(input.value).toBe('http://localhost:3334/share/raw-tok')
  })

  it('link section default expiry is 48 hours', async () => {
    render(<Harness />)
    // base-ui Select renders the selected option's VALUE before the
    // listbox mounts; 172800s == 48 hours (the default preset).
    expect(screen.getByTestId('share-expiry-select')).toHaveTextContent('172800')
  })

  it('copy button copies the generated URL', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.assign(navigator, { clipboard: { writeText } })
    render(<Harness />)
    fireEvent.click(screen.getByTestId('share-generate-link-button'))
    const copyBtn = await screen.findByTestId('share-copy-link-button')
    fireEvent.click(copyBtn)
    expect(writeText).toHaveBeenCalledWith('http://localhost:3334/share/raw-tok')
  })

  it('active links list renders existing links', async () => {
    const links: ShareLink[] = [
      {
        id: 'link-9',
        scopedBlocks: [OBJECT_ID],
        expiresAt: '2026-06-01T10:00:00Z',
        createdAt: '2026-05-20T10:00:00Z',
        lastUsedAt: null,
      },
    ]
    vi.mocked(listShareLinks).mockResolvedValue(links)
    render(<Harness />)
    await waitFor(() => {
      expect(screen.getByTestId('share-links-list')).toBeInTheDocument()
    })
    expect(screen.getByTestId('share-link-revoke-link-9')).toBeInTheDocument()
  })

  it('revoking a link confirms then calls revokeShareLink', async () => {
    const links: ShareLink[] = [
      {
        id: 'link-9',
        scopedBlocks: [OBJECT_ID],
        expiresAt: '2026-06-01T10:00:00Z',
        createdAt: '2026-05-20T10:00:00Z',
        lastUsedAt: null,
      },
    ]
    vi.mocked(listShareLinks).mockResolvedValue(links)
    render(<Harness />)
    await waitFor(() => {
      expect(screen.getByTestId('share-link-revoke-link-9')).toBeInTheDocument()
    })
    fireEvent.click(screen.getByTestId('share-link-revoke-link-9'))
    await waitFor(() => {
      expect(screen.getByTestId('share-link-revoke-confirm')).toBeInTheDocument()
    })
    fireEvent.click(screen.getByTestId('share-link-revoke-confirm-action'))
    await waitFor(() => {
      expect(revokeShareLink).toHaveBeenCalledWith('link-9')
    })
  })

  // intelligence/share-with-agents
  it('shares with the person\'s own Claude, and names it in the access list', async () => {
    render(
      <Harness
        initialData={[
          {
            id: 't-agent',
            relation: 'viewer',
            subjectType: 'agent',
            subjectId: 'agent-local',
            subjectLabel: 'local:me@example.test',
            grantedBy: null,
            createdAt: '2026-11-24T10:00:00Z',
          },
          {
            id: 't-other',
            relation: 'viewer',
            subjectType: 'agent',
            subjectId: 'agent-of-bob',
            subjectLabel: 'mobile:bob@example.test',
            grantedBy: null,
            createdAt: '2026-11-24T10:00:00Z',
          },
        ]}
      />,
    )
    const shareLocal = await screen.findByRole('button', { name: 'Share with Claude' })
    expect(screen.getByRole('button', { name: 'Share with Claude mobile' })).toBeInTheDocument()
    fireEvent.click(shareLocal)
    await waitFor(() =>
      expect(grantPermission).toHaveBeenCalledWith({
        objectId: OBJECT_ID,
        relation: 'viewer',
        subjectType: 'agent',
        subjectId: 'agent-local',
      }),
    )
    const list = await screen.findByTestId('share-access-list')
    expect(list).toHaveTextContent('Claude')
    expect(list).toHaveTextContent('Claude mobile of bob@example.test')
    expect(list).not.toHaveTextContent('local:me@example.test')
  })
})
