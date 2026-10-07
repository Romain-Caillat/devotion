import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import * as questions from '@/lib/questions'
import type { QuestionEvent } from '@/lib/questions'
import type { WidgetLayoutEntry } from '@/lib/types'
import { notePolicy, purgeNever } from '@/lib/offline/readCache'
import {
  memoryVault,
  resetStoreForTests,
  setCurrentVault,
  setStoragePolicyResolver,
  setVaultReady,
  type Vault,
} from '@/lib/offline/store'
import { readKeptAnswer } from './keptAnswers'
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

  describe('with the account’s vault (intelligence/cache-model-calls)', () => {
    let vault: Vault
    const question = 'Quelles factures sont en retard ?'
    const answer = (text: string) =>
      frames([
        { type: 'citation', citation: { id: 'e1', title: 'Facture EDF', kind: 'entry', databaseId: 'db-factures' } },
        { type: 'token', text },
        { type: 'done', stop: 'end_turn' },
      ])

    beforeEach(() => {
      vault = memoryVault()
      setCurrentVault(vault)
      setVaultReady(Promise.resolve(vault))
    })
    afterEach(() => resetStoreForTests())

    it('an answer from earlier today survives a new tab, and costs no new question', async () => {
      ask.mockImplementation(() => answer('Deux factures.'))
      renderBody()
      expect(await screen.findByText('Deux factures.')).toBeInTheDocument()
      await waitFor(async () => expect((await readKeptAnswer('w-q', question))?.text).toBe('Deux factures.'))
      const ids = (await vault.list('meta')).map((r) => r.id)
      expect(ids.some((id) => id.includes('factures'))).toBe(false)

      // A new tab: the in-memory answers are gone, the vault is not.
      clearQuestionAnswers()
      renderBody()
      expect(await screen.findByText('Deux factures.')).toBeInTheDocument()
      expect(ask).toHaveBeenCalledTimes(1)
    })

    it('an answer from an earlier day is asked again', async () => {
      ask.mockImplementation(() => answer('Deux factures.'))
      renderBody()
      expect(await screen.findByText('Deux factures.')).toBeInTheDocument()
      clearQuestionAnswers()
      const tomorrow = new Date()
      tomorrow.setDate(tomorrow.getDate() + 1)
      vi.useFakeTimers({ toFake: ['Date'] })
      vi.setSystemTime(tomorrow)
      try {
        ask.mockImplementation(() => answer('Une facture.'))
        renderBody()
        expect(await screen.findByText('Une facture.')).toBeInTheDocument()
        expect(ask).toHaveBeenCalledTimes(2)
      } finally {
        vi.useRealTimers()
      }
    })

    it('nothing is kept when a cited database keeps nothing on this device', async () => {
      setStoragePolicyResolver((id) => (id === 'db-factures' ? 'never' : 'visited'))
      ask.mockImplementation(() => answer('Deux factures.'))
      renderBody()
      expect(await screen.findByText('Deux factures.')).toBeInTheDocument()
      await new Promise((r) => setTimeout(r, 20))
      expect(await vault.list('meta')).toEqual([])
    })

    it('a database read for the answer but not cited still keeps it off the device', async () => {
      setStoragePolicyResolver((id) => (id === 'db-secret' ? 'never' : 'visited'))
      ask.mockImplementation(() =>
        frames([
          { type: 'citation', citation: { id: 'e1', title: 'Facture EDF', kind: 'entry', databaseId: 'db-factures' } },
          { type: 'token', text: 'Deux factures.' },
          { type: 'sources', blockIds: ['e1', 'db-factures', 'e9', 'db-secret'] },
          { type: 'done', stop: 'end_turn' },
        ]),
      )
      renderBody()
      expect(await screen.findByText('Deux factures.')).toBeInTheDocument()
      await new Promise((r) => setTimeout(r, 20))
      expect(await vault.list('meta')).toEqual([])
    })

    it('a database set to keep nothing later purges the kept answer', async () => {
      ask.mockImplementation(() => answer('Deux factures.'))
      renderBody()
      await waitFor(async () => expect(await vault.list('meta')).toHaveLength(1))
      notePolicy('db-factures', 'never')
      try {
        await purgeNever(vault)
        expect(await vault.list('meta')).toEqual([])
      } finally {
        notePolicy('db-factures', 'visited')
      }
    })
  })

  it('on a wall or a restricted device, shows a neutral line and asks nothing', () => {
    renderBody(true)
    expect(screen.getByText('Questions are asked from your personal devices.')).toBeInTheDocument()
    expect(ask).not.toHaveBeenCalled()
  })
})
