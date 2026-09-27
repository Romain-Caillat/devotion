import { Component, type ErrorInfo, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'

interface Props {
  children: ReactNode
}

interface State {
  error: Error | null
}

export class ErrorBoundary extends Component<Props, State> {
  state: State = { error: null }

  static getDerivedStateFromError(error: Error): State {
    return { error }
  }

  componentDidCatch(error: Error, info: ErrorInfo): void {
    // Surface the crash in the browser console with the React component
    // stack so it is reachable without a remote error-reporting service.
    // A production setup should swap this for Sentry/Bugsnag.
    console.error('ErrorBoundary caught', error, info.componentStack)
  }

  private handleReload = () => {
    this.setState({ error: null })
  }

  render(): ReactNode {
    if (this.state.error) {
      return <CrashScreen error={this.state.error} onRetry={this.handleReload} />
    }
    return this.props.children
  }
}

/** The fallback, a function component so it can use `useTranslation`. */
function CrashScreen({ error, onRetry }: { error: Error; onRetry: () => void }) {
  const { t } = useTranslation('shell')
  return (
    <div className="flex min-h-screen items-center justify-center bg-background p-8">
      <div className="max-w-md space-y-4 text-center">
        <h1 className="text-2xl font-bold text-foreground">{t('errorBoundary.title')}</h1>
        <p className="text-sm text-muted-foreground">
          {error.message || t('errorBoundary.fallback')}
        </p>
        <button
          type="button"
          onClick={onRetry}
          className="rounded-md bg-primary px-4 py-2 text-sm font-medium text-primary-foreground hover:bg-primary/90"
        >
          {t('errorBoundary.retry')}
        </button>
      </div>
    </div>
  )
}
