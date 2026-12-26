import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { expect, it, vi } from 'vitest'
import { PageMenu } from './PageMenu'

it('replaces the page only once confirmed', async () => {
  const onImportMarkdown = vi.fn()
  render(
    <PageMenu
      title="Notes"
      onExportMarkdown={() => ''}
      onExportHtml={() => ''}
      onImportMarkdown={onImportMarkdown}
      onImportHtml={vi.fn()}
    />,
  )
  const file = new File(['# New'], 'new.md')
  Object.defineProperty(file, 'text', { value: async () => '# New' })
  const choose = () => fireEvent.change(screen.getByTestId('page-import-input'), { target: { files: [file] } })

  choose()
  fireEvent.click(await screen.findByRole('button', { name: 'Cancel' }))
  expect(onImportMarkdown).not.toHaveBeenCalled()

  await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
  choose()
  fireEvent.click(await screen.findByRole('button', { name: 'Replace' }))
  await waitFor(() => expect(onImportMarkdown).toHaveBeenCalledWith('# New'))
})
