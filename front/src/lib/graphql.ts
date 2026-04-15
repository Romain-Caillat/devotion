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
  // Force POST for every query. `@urql/core` v5 changed the default from
  // `false` to `"within-url-limit"`, which means small queries are sent
  // as `GET /api/graphql?query=...`. Our backend serves the GraphiQL
  // playground on `GET /api/graphql` (see main.rs), so a GET query comes
  // back as an HTML page that urql then surfaces as a network error whose
  // message is the raw GraphiQL HTML. Pinning `preferGetMethod: false`
  // keeps every query on the POST path where `graphql_handler` lives.
  preferGetMethod: false,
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
