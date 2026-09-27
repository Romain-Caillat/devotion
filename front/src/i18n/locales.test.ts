import { describe, expect, it } from 'vitest'
import fr from './locales/fr/index.ts'
import en from './locales/en/index.ts'
import { NAMESPACES } from './config'

// platform/translate-the-interface — the two catalogs must say the same
// things. French is the typed reference, so a key missing in English
// would only show up at run time (as French); this catches it first.

const PLURAL = /_(zero|one|two|few|many|other)$/

function flatten(tree: unknown, prefix = ''): string[] {
  if (typeof tree !== 'object' || tree === null) return [prefix]
  return Object.entries(tree).flatMap(([k, v]) => flatten(v, prefix ? `${prefix}.${k}` : k))
}

/** key → plural forms present (empty set for a plain string). */
function shape(catalog: Record<string, unknown>): Map<string, Set<string>> {
  const out = new Map<string, Set<string>>()
  for (const [ns, tree] of Object.entries(catalog)) {
    for (const key of flatten(tree)) {
      if (!key) continue
      const base = `${ns}:${key.replace(PLURAL, '')}`
      const forms = out.get(base) ?? new Set<string>()
      const form = key.match(PLURAL)?.[1]
      if (form) forms.add(form)
      out.set(base, forms)
    }
  }
  return out
}

describe('translation catalogs', () => {
  const frShape = shape(fr)
  const enShape = shape(en)

  it('declare every namespace in both languages', () => {
    expect(Object.keys(fr).sort()).toEqual([...NAMESPACES].sort())
    expect(Object.keys(en).sort()).toEqual([...NAMESPACES].sort())
  })

  it('have the same keys in French and English', () => {
    const missingInEn = [...frShape.keys()].filter((k) => !enShape.has(k))
    const missingInFr = [...enShape.keys()].filter((k) => !frShape.has(k))
    expect({ missingInEn, missingInFr }).toEqual({ missingInEn: [], missingInFr: [] })
  })

  it('give every plural the forms its language needs', () => {
    // French has a "many" form (1 000 000 de…): without it, i18next
    // prints the raw key for large counts.
    const bad: string[] = []
    for (const [key, forms] of frShape) {
      if (forms.size && !['one', 'many', 'other'].every((f) => forms.has(f))) bad.push(`fr ${key}`)
    }
    for (const [key, forms] of enShape) {
      if (forms.size && !['one', 'other'].every((f) => forms.has(f))) bad.push(`en ${key}`)
    }
    expect(bad).toEqual([])
  })
})
