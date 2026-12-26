import { describe, expect, it } from 'vitest'
import { parsePanels, pluginText } from './plugins'

const parts = (...items: unknown[]) => parsePanels({ panels: { main: items } }).main

describe('parsePanels', () => {
  it('keeps the parts it knows and drops the broken ones', () => {
    const slider = { type: 'slider', action: 'set', key: 'level', label: 'Level', min: 0, max: 10, value: 3 }
    expect(
      parts(
        slider,
        { ...slider, value: '3' },
        { ...slider, action: undefined },
        { ...slider, label: undefined },
        { type: 'html', html: '<b>' },
        { type: 'color', action: 'set', label: 'C', value: 'red' },
        null,
        'text',
      ),
    ).toEqual([slider])
    for (const nothing of [null, 'x', [], {}, { panels: 3 }]) expect(parsePanels(nothing)).toEqual({})
  })

  it.each(['image', 'dial'])('only takes pictures carried in the answer (%s)', (type) => {
    const image = (src: string) => parts({ type, src, alt: 'x', action: 'input', label: 'Knob' }).length
    expect(image('data:image/svg+xml;base64,PHN2Zy8+')).toBe(1)
    for (const src of [
      'https://spy.example/pixel.png',
      '//spy.example/x',
      'javascript:alert(1)',
      'data:text/html;base64,PGI+',
      'data:image/svg+xml,<svg/>',
    ]) {
      expect(image(src)).toBe(0)
    }
  })

  it('takes a level only with its step, both in range', () => {
    const scale = (level: unknown, step: unknown) => {
      const src = 'data:image/svg+xml;base64,PHN2Zy8+'
      const [part] = parts({ type: 'dial', action: 'input', label: 'Knob', src, alt: 'x', level, step })
      return part.type === 'dial' && part.scale
    }
    expect(scale(0.6, 0.05)).toEqual({ level: 0.6, step: 0.05 })
    for (const [level, step] of [[0.6], [undefined, 0.05], [1.2, 0.05], [0.6, 0], ['0.6', 0.05]]) {
      expect(scale(level, step)).toBeNull()
    }
  })

  it('opens one level of sections only', () => {
    const status = { type: 'status', tone: 'good', text: 'ok' }
    const inner = { type: 'section', title: 'Inner', items: [status] }
    expect(parts({ type: 'section', title: 'Outer', items: [status, inner] })).toEqual([
      { type: 'section', title: 'Outer', items: [status] },
    ])
  })
})

describe('pluginText', () => {
  it('falls back to English', () => {
    expect(pluginText({ en: 'Knob', fr: 'Molette' }, 'fr-FR')).toBe('Molette')
    expect(pluginText({ en: 'Knob' }, 'fr')).toBe('Knob')
    expect(pluginText('Sonos', 'fr')).toBe('Sonos')
  })
})
