import { render, screen, waitFor } from '@testing-library/react'
import { describe, it, expect, vi } from 'vitest'
import { MemoryRouter } from 'react-router'
import { DatabaseViewElement } from './database-view-node'

vi.mock('@/features/database', () => ({
  DatabaseView: ({
    blockId,
    notFoundFallback,
  }: {
    blockId: string
    notFoundFallback?: React.ReactNode
  }) =>
    blockId === 'missing' ? (
      <>{notFoundFallback}</>
    ) : (
      <div data-testid="embedded-database">Database {blockId}</div>
    ),
}))

// PlateElement wraps children in Slate's editable machinery, which needs
// a real Slate editor context we don't want to stand up here — the node
// under test is a plain presentational shell around `<DatabaseView>`, so
// stub it down to a div.
vi.mock('platejs/react', () => ({
  PlateElement: ({ children, ...props }: { children: React.ReactNode }) => (
    <div {...props}>{children}</div>
  ),
}))

function renderNode(collectionId: string) {
  return render(
    <MemoryRouter>
      <DatabaseViewElement
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        {...({
          element: { type: 'database_view', collectionId, children: [{ text: '' }] },
          children: null,
        } as any)}
      />
    </MemoryRouter>,
  )
}

describe('DatabaseViewElement', () => {
  it('renders the embedded database for a live collection', async () => {
    renderNode('collection-1')
    await waitFor(() => {
      expect(screen.getByTestId('embedded-database')).toHaveTextContent('collection-1')
    })
  })

  it('shows a placeholder, not a crash, when the collection is gone', async () => {
    renderNode('missing')
    await waitFor(() => {
      expect(screen.getByText('Database deleted')).toBeInTheDocument()
    })
    expect(screen.queryByTestId('embedded-database')).not.toBeInTheDocument()
  })
})
