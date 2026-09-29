import js from '@eslint/js'
import globals from 'globals'
import reactHooks from 'eslint-plugin-react-hooks'
import reactRefresh from 'eslint-plugin-react-refresh'
import tseslint from 'typescript-eslint'
import { defineConfig, globalIgnores } from 'eslint/config'
import noUiLiteral from './eslint-rules/no-ui-literal.js'

// Vendored shadcn/ui + Plate components. These are imported from
// upstream registries with their own style conventions (lots of
// `any`, unused vars, console calls) and fixes should be sent
// upstream — rewriting them here would drift on every re-import.
// They get only the no-UI-text rule below: the editor's screens live
// there, and their words must be translated like everyone else's.
const VENDORED = ['src/components/ui/**', 'src/components/editor/plugins/**']

export default defineConfig([
  globalIgnores(['dist']),
  {
    files: ['**/*.{ts,tsx}'],
    ignores: VENDORED,
    extends: [
      js.configs.recommended,
      tseslint.configs.recommended,
      reactHooks.configs.flat.recommended,
      reactRefresh.configs.vite,
    ],
    languageOptions: {
      ecmaVersion: 2020,
      globals: globals.browser,
    },
    rules: {
      // Dev-only HMR optimization — a file exporting both a component
      // and a helper is fine for our codebase. Keeping this as `error`
      // would force pointless file splits (e.g. `escapeHtml` next to
      // `PlateEditor`). Vite HMR still works; we just don't get the
      // fast-refresh optimization for those files.
      'react-refresh/only-export-components': 'off',
      // Too strict for the current patterns — our sync reset effects
      // (SearchPalette, TrashView refresh) are legit and rewriting
      // them to avoid setState-in-effect would obscure the intent.
      // Revisit once React's own guidance stabilizes.
      'react-hooks/set-state-in-effect': 'off',
      // A leading underscore marks a binding kept on purpose (an
      // ignored loop value, a prop accepted for API compatibility).
      '@typescript-eslint/no-unused-vars': [
        'error',
        { argsIgnorePattern: '^_', varsIgnorePattern: '^_', destructuredArrayIgnorePattern: '^_' },
      ],
    },
  },
  {
    // Vendored files carry upstream `eslint-disable react-hooks/...`
    // comments: the plugin is loaded (no rule turned on) so they resolve.
    files: VENDORED,
    plugins: { 'react-hooks': reactHooks },
  },
  {
    // platform/translate-the-interface — every word a person reads
    // comes from t(). Tests run in English and assert on text, so they
    // are out of scope.
    files: ['src/**/*.{ts,tsx}'],
    ignores: ['src/**/*.test.{ts,tsx}', 'src/test/**', 'src/test-setup.ts'],
    languageOptions: {
      parser: tseslint.parser,
    },
    // Vendored files carry upstream eslint-disable comments naming
    // rules this block does not load; they are not ours to report.
    linterOptions: { reportUnusedDisableDirectives: 'off' },
    plugins: { devotion: { rules: { 'no-ui-literal': noUiLiteral } } },
    rules: {
      'devotion/no-ui-literal': 'error',
    },
  },
])
