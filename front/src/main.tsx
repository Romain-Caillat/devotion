import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { Provider as UrqlProvider } from 'urql'
import './index.css'
import App from './App.tsx'
import { Toaster } from '@/components/ui/sonner'
import { graphqlClient } from '@/lib/graphql'

// Apply dark mode based on OS preference
function applyTheme() {
  if (window.matchMedia('(prefers-color-scheme: dark)').matches) {
    document.documentElement.classList.add('dark')
  } else {
    document.documentElement.classList.remove('dark')
  }
}

applyTheme()
window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', applyTheme)

const rootEl = document.getElementById('root')
if (!rootEl) throw new Error('Root element #root not found in DOM')

createRoot(rootEl).render(
  <StrictMode>
    <UrqlProvider value={graphqlClient}>
      <App />
      <Toaster position="bottom-right" richColors toastOptions={{ duration: 3000 }} />
    </UrqlProvider>
  </StrictMode>,
)
