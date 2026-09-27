import 'i18next'
import type fr from './locales/fr/index.ts'

// platform/translate-the-interface — type-safe keys. French is the
// reference shape: `t('auth:login.title')` compiles, a typo does not.
// Parity with English is checked by i18n/locales.test.ts.
declare module 'i18next' {
  interface CustomTypeOptions {
    defaultNS: 'common'
    resources: typeof fr
  }
}
