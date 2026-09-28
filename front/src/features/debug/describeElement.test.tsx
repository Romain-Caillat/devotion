import { render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it } from 'vitest'
import { MAX_HTML, cssPath, describeElement, reactComponents } from './describeElement'

afterEach(() => {
  document.body.innerHTML = ''
})

describe('describeElement', () => {
  it('gives a path that finds the very element again among look-alike siblings', () => {
    document.body.innerHTML = `
      <main>
        <ul><li><button>A</button></li><li><button>B</button><button>C</button></li></ul>
        <div id="dup"><span>x</span></div><div id="dup"><span>y</span></div>
        <section id=":r1:"><p>one</p><p>two</p></section>
      </main>`
    const targets = [
      ...Array.from(document.querySelectorAll('button')),
      ...Array.from(document.querySelectorAll('span')),
      ...Array.from(document.querySelectorAll('p')),
    ]
    for (const el of targets) {
      expect(document.querySelector(cssPath(el))).toBe(el)
    }
  })

  it('names the React components around the element', () => {
    function SaveButton() {
      return <button>Save</button>
    }
    function Toolbar() {
      return (
        <div>
          <SaveButton />
        </div>
      )
    }
    render(<Toolbar />)
    const info = describeElement(screen.getByRole('button'))
    expect(info.components.slice(0, 2)).toEqual(['SaveButton', 'Toolbar'])
  })

  it('in a production build, trusts displayName only, not minified names', () => {
    // What a build leaves: `Jr` is a minified name, `Toolbar` was named
    // by build-plugins/componentNames.ts.
    const Jr = () => <button>Save</button>
    function Qx() {
      return (
        <div>
          <Jr />
        </div>
      )
    }
    Qx.displayName = 'Toolbar'
    render(<Qx />)
    expect(reactComponents(screen.getByRole('button'), false)).toEqual(['Toolbar'])
  })

  it('keeps the markup and text short', () => {
    document.body.innerHTML = `<div class="a b">${'word '.repeat(2000)}</div>`
    const info = describeElement(document.querySelector('div')!)
    expect(info.html.length).toBeLessThanOrEqual(MAX_HTML + 1)
    expect(info.text.length).toBeLessThanOrEqual(201)
    expect(info.classes).toEqual(['a', 'b'])
  })
})
