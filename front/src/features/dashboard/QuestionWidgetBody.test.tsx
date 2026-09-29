import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import * as questions from '@/lib/questions'
import type { QuestionEvent } from '@/lib/questions'
import type { WidgetLayoutEntry } from '@/lib/types'
import { clearQuestionAnswers, QuestionWidgetBody } from './QuestionWidgetBody'

vi.mock('@/lib/questions', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/questions')>()
  return { ...actual, askDevotion: vi.fn() }
})

const ask = vi.mocked(questions.askDevotion)

const entry: WidgetLayoutEntry = {
  id: 'w-q',
  type: 'question',
  dataSourceId: null,
  x: 0,
  y: 0,
  w: 2,
  h: 3,
  config: { question: 'Quelles factures sont en retard ?' },
}

async function* frames(list: QuestionEvent[]): AsyncGenerator<QuestionEvent> {
  for (const ev of list) yield ev
}

function renderBody(unavailable = false) {
  return render(
    <MemoryRouter>
      <QuestionWidgetBody entry={entry} unavailable={unavailable} />
    </MemoryRouter>,
  )
}

describe('QuestionWidgetBody', () => {
  beforeEach(() => {
    ask.mockReset()
    clearQuestionAnswers()
  })

  it('asks the question with the reader’s rights on first display, then only on refresh', async () => {
    ask.mockImplementation(() => frames([{ type: 'token', text: 'Deux factures.' }, { type: 'done', stop: 'end_turn' }]))
    const { unmount } = renderBody()
    expect(await screen.findByText('Deux factures.')).toBeInTheDocument()
    expect(ask).toHaveBeenCalledTimes(1)
    expect(ask.mock.calls[0][0]).toBe('Quelles factures sont en retard ?')

    // Coming back to the dashboard shows the kept answer, no new call.
    unmount()
    renderBody()
    expect(screen.getByText('Deux factures.')).toBeInTheDocument()
    expect(ask).toHaveBeenCalledTimes(1)

    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }))
    await waitFor(() => expect(ask).toHaveBeenCalledTimes(2))
  })

  it('on a wall or a restricted device, shows a neutral line and asks nothing', () => {
    renderBody(true)
    expect(screen.getByText('Questions are asked from your personal devices.')).toBeInTheDocument()
    expect(ask).not.toHaveBeenCalled()
  })
})
