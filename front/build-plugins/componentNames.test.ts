import { describe, expect, it } from 'vitest'
import { nameComponents } from './componentNames'

describe('nameComponents', () => {
  it('names each top-level component once', () => {
    const src = [
      "import { forwardRef, memo } from 'react'",
      'export function SaveButton() { return null }',
      'export default function Page<T>(p: T) { return null }',
      'function Row() { return null }',
      'export const Card = forwardRef<HTMLDivElement>((p, ref) => null)',
      'const Item = memo(function Item() { return null })',
      'const Arrow = (p: { a: number }) => null',
      'export const Typed: React.FC = () => null',
    ].join('\n')
    const out = nameComponents(src)!
    expect(out.startsWith(src)).toBe(true)
    const added = out.slice(src.length).trim().split('\n')
    expect(added).toEqual([
      'SaveButton.displayName ??= "SaveButton";',
      'Page.displayName ??= "Page";',
      'Row.displayName ??= "Row";',
      'Card.displayName ??= "Card";',
      'Item.displayName ??= "Item";',
      'Arrow.displayName ??= "Arrow";',
      'Typed.displayName ??= "Typed";',
    ])
  })

  it('leaves helpers, constants, nested functions and schemas alone', () => {
    const src = [
      'export function useThing() {}',
      'function helper() {}',
      'const MAX = 3',
      'const NOOP = () => {}',
      "const Schema = z.object({})",
      'export function outer() {',
      '  function Inner() { return null }',
      '  return Inner',
      '}',
    ].join('\n')
    expect(nameComponents(src)).toBeNull()
  })
})
