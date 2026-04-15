import js from '@eslint/js'
import globals from 'globals'
import reactHooks from 'eslint-plugin-react-hooks'
import reactRefresh from 'eslint-plugin-react-refresh'
import tseslint from 'typescript-eslint'
import { defineConfig, globalIgnores } from 'eslint/config'

export default defineConfig([
  globalIgnores([
    'dist',
    // Vendored shadcn/ui + Plate components. These are imported from
    // upstream registries with their own style conventions (lots of
    // `any`, unused vars, console calls) and fixes should be sent
    // upstream — rewriting them here would drift on every re-import.
    // Our own code under `src/features`, `src/lib`, `src/components`
    // (top-level) and the App/main entries stays fully linted.
    'src/components/ui/**',
    'src/components/editor/plugins/**',
  ]),
  {
    files: ['**/*.{ts,tsx}'],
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
    },
  },
])
