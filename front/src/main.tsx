import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { Provider as UrqlProvider } from 'urql'
import './index.css'
import App from './App.tsx'
import { Toaster } from '@/components/ui/sonner'
import { graphqlClient } from '@/lib/graphql'
import { ErrorBoundary } from '@/components/ErrorBoundary'
import { AuthProvider } from '@/lib/auth'
import { initI18n } from '@/i18n'
import { initTheme } from '@/lib/theme'
import { getDebugMode } from '@/lib/debugMode'
import { installConsoleBuffer } from '@/lib/consoleBuffer'
import { installAutoLock } from '@/lib/crypto/session'
import { registerAppShell } from '@/lib/appShell'
import { loadLastAccount } from '@/lib/lastAccount'
import { installSync } from '@/lib/offline/sync'

initTheme()
// platform/report-ui-feedback — keep recent console errors for debug
// reports, only when debug mode is on.
if (getDebugMode()) installConsoleBuffer()
// access/enforce-encryption-tiers — unlocked keys go when the page is
// hidden (screen sleep, app switched away) or their time is up.
installAutoLock()
// platform/work-offline — the account's vault follows what other devices
// change (through the server) once it is open.
installSync()

// Global handlers for uncaught synchronous errors and unhandled promise
// rejections — anything that bypasses React's boundary still lands in
// the browser console instead of failing silently.
window.addEventListener('error', (event) => {
  console.error('window.onerror', event.error ?? event.message)
})
window.addEventListener('unhandledrejection', (event) => {
  console.error('unhandledrejection', event.reason)
})

const rootEl = document.getElementById('root')
if (!rootEl) throw new Error('Root element #root not found in DOM')

// platform/translate-the-interface — render once the detected language's
// texts are loaded: no Suspense boundary, no flash of the wrong language.
// If they fail to load, render anyway (keys beat a blank screen).
// platform/work-offline — the last account known here is read before the
// first render: an offline start opens its shell (and its vault) at once.
await Promise.all([
  initI18n().catch((err: unknown) => console.error('i18n init failed', err)),
  loadLastAccount().catch((err: unknown) => console.error('last account not read', err)),
])

createRoot(rootEl).render(
  <StrictMode>
    <ErrorBoundary>
      <UrqlProvider value={graphqlClient}>
        <AuthProvider>
          <App />
          <Toaster
            position="bottom-right"
            richColors
            closeButton
            // Phones: stack toasts above the bottom navigation bar and
            // the floating create button instead of over them.
            mobileOffset={{ bottom: 'calc(9rem + env(safe-area-inset-bottom))' }}
            toastOptions={{ duration: 3000 }}
          />
        </AuthProvider>
      </UrqlProvider>
    </ErrorBoundary>
  </StrictMode>,
)

// platform/work-offline — keep the built app on this browser so it
// starts without network (web build only).
registerAppShell()
