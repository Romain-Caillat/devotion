import { Client, cacheExchange, fetchExchange, subscriptionExchange } from 'urql'
import { createClient as createWSClient } from 'graphql-ws'

// Build WebSocket URL from current location (works in dev with Vite proxy and prod)
function buildWsUrl(): string {
  if (typeof window === 'undefined') return 'ws://localhost:3333/api/graphql/ws'
  const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:'
  return `${protocol}//${window.location.host}/api/graphql/ws`
}

const wsClient = createWSClient({
  url: buildWsUrl(),
  lazy: true,
  retryAttempts: 5,
})

export const graphqlClient = new Client({
  url: '/api/graphql',
  exchanges: [
    cacheExchange,
    fetchExchange,
    subscriptionExchange({
      forwardSubscription(request) {
        const input = { ...request, query: request.query || '' }
        return {
          subscribe(sink) {
            const unsubscribe = wsClient.subscribe(input, sink)
            return { unsubscribe }
          },
        }
      },
    }),
  ],
})
