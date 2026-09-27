import { describe, expect, it } from 'vitest'

import { runClock } from './clock'
import { cellText, cellValue, readProgram, type ActionButtonNode } from './model'

const node = (extra: Partial<ActionButtonNode>): ActionButtonNode => ({
  type: 'template_button',
  children: [{ text: '' }],
  ...extra,
})

describe('action button steps', () => {
  it('reads a former template button as one step, and a fresh button as none', () => {
    const template = [{ type: 'p', children: [{ text: 'Agenda' }] }]
    expect(readProgram(node({ template })).steps).toEqual([
      { type: 'insertContent', id: 'legacy-template', target: { kind: 'here' }, content: template },
    ])
    expect(readProgram(node({})).steps).toEqual([])
    const actions = { version: 1, steps: [{ type: 'open' as const, id: 'a', target: { kind: 'previous' as const } }] }
    expect(readProgram(node({ actions, template })).steps).toBe(actions.steps)
  })

  it('stores a typed day the way the date picker does', () => {
    expect(cellValue('date', '2026-10-01')).toBe('2026-10-01T00:00:00Z')
    expect(cellValue('date', '{today}')).toBe('{today}')
    expect(cellText('2026-10-01T00:00:00Z')).toBe('2026-10-01')
    expect(cellValue('multi-select', 'a, b,,c')).toEqual(['a', 'b', 'c'])
    expect(cellValue('number', '3,5')).toBe(3.5)
  })

  it('sends the local day and offset, not the UTC ones', () => {
    const clock = runClock(new Date(2026, 8, 27, 0, 30, 0))
    expect(clock.today).toBe('2026-09-27')
    expect(clock.now.startsWith('2026-09-27T00:30:00')).toBe(true)
    expect(new Date(clock.now).getTime()).toBe(new Date(2026, 8, 27, 0, 30, 0).getTime())
  })
})
