/**
 * platform/report-ui-feedback — keep the names of the app's own React
 * components in production builds, so debug reports can say which
 * component an element belongs to (`elements[].components`).
 *
 * The minifier renames functions, and React only knows a component by
 * its function. Keeping every name (`output.keepNames`) costs ~7% of the
 * bundle because it covers every dependency too; this names only the
 * components declared at the top level of `src/**\/*.tsx` (vendored UI
 * primitives excepted) by appending `X.displayName ??= "X"`, a string
 * the minifier leaves alone and `describeElement.ts` reads. Measured on
 * the full build: +7 KB raw, +2 KB gzipped (~0.1%).
 */
import type { Plugin } from 'vite'

// PascalCase, not SCREAMING_CASE (`NOOP` is no component).
const NAME = String.raw`([A-Z](?=[A-Za-z0-9_]*[a-z])[A-Za-z0-9_]*)`
// `function Foo(`, `export function Foo<T>(`, `export default function Foo(`
const FUNCTION = new RegExp(String.raw`^(?:export\s+(?:default\s+)?)?function\s+${NAME}\s*[(<]`, 'gm')
// `const Foo = (`, `export const Foo = forwardRef(`, `const Foo = React.memo(`
const CONST = new RegExp(
  String.raw`^(?:export\s+)?const\s+${NAME}(?:\s*:[^=\n]+)?\s*=\s*(?:\(|function\b|(?:React\.)?(?:forwardRef|memo)\s*[(<])`,
  'gm',
)

/** The source with a `displayName` for each top-level component. */
export function nameComponents(code: string): string | null {
  const names = new Set<string>()
  for (const re of [FUNCTION, CONST]) {
    for (const m of code.matchAll(re)) names.add(m[1])
  }
  if (names.size === 0) return null
  const lines = [...names].map((n) => `${n}.displayName ??= ${JSON.stringify(n)};`)
  return `${code}\n${lines.join('\n')}\n`
}

const APP_COMPONENT = /\/src\/.*\.tsx$/
const TEST = /\.test\.tsx$/
// Vendored shadcn/Plate primitives: they export more than the app uses
// (knip.json ignores them for that reason), the assignment would keep
// the unused ones in the bundle, and "Button" says little in a report.
const VENDORED = /\/src\/components\/ui\//

/** Build only: the dev server has the real names already. */
export function componentNames(): Plugin {
  return {
    name: 'devotion:component-names',
    apply: 'build',
    enforce: 'pre',
    transform(code, id) {
      const file = id.split('?')[0]
      if (file.includes('/node_modules/') || !APP_COMPONENT.test(file) || TEST.test(file) || VENDORED.test(file)) return null
      const out = nameComponents(code)
      return out === null ? null : { code: out, map: null }
    },
  }
}
