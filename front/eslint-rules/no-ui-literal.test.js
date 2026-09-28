import { describe, it } from 'vitest'
import { RuleTester } from 'eslint'
import tseslint from 'typescript-eslint'
import rule from './no-ui-literal.js'

RuleTester.describe = describe
RuleTester.it = it

const tester = new RuleTester({
  languageOptions: {
    parser: tseslint.parser,
    parserOptions: { ecmaFeatures: { jsx: true } },
  },
})

const error = [{ messageId: 'literal' }]

tester.run('no-ui-literal', rule, {
  valid: [
    "const a = <p>{t('page.title')}</p>",
    'const a = <span>·</span>',
    'const a = <span>{count} / {total}</span>',
    "const a = <input aria-label={t('search.label')} className=\"flex gap-2\" data-testid=\"search\" />",
    "toast.error(t('save.failed'))",
    "const kind = cond ? 'table' : 'board'",
    `const a = (
      <p>
        {/* eslint-disable-next-line rule-to-test/no-ui-literal -- product name */}
        Devotion
      </p>
    )`,
  ],
  invalid: [
    { code: 'const a = <p>Save</p>', errors: error },
    { code: "const a = <p>{done ? 'Saved' : 'Saving'}</p>", errors: [...error, ...error] },
    { code: 'const a = <button aria-label="Close" />', errors: error },
    { code: "const a = <input placeholder={'Search…'} />", errors: error },
    { code: "toast.success('Link copied')", errors: error },
    { code: 'const a = <p>{`Hello`}</p>', errors: error },
  ],
})
