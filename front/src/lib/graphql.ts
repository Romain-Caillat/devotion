import { Client, cacheExchange, fetchExchange, subscriptionExchange } from 'urql'
import { createClient as createWSClient } from 'graphql-ws'
import { currentAccessToken, deviceGraphqlFetch, fetchWithRefreshOn401, waitForSession } from './api'
import { vaultExchange } from './offline/vaultExchange'
import { apiUrl, requestCredentials, wsOrigin } from './serverOrigin'

// Story 4.4 — guest share-token registry. `<GuestView>` calls
// `setGuestToken(raw)` on mount so every GraphQL request (HTTP + WS)
// from the chromeless guest surface carries the token. The backend
// middleware reads `X-Share-Token` (HTTP) / `?st=` (WS upgrade) and
// synthesises the `Guest` CallerIdentity. Cleared on unmount.
let guestToken: string | null = null
export function setGuestToken(token: string | null): void {
  guestToken = token
}

// access/register-devices — set through `api.setDeviceMode`. A paired
// wall's credential is an HttpOnly cookie the browser sends by itself;
// requests only say they speak for the device, and never carry the
// user's token.
let deviceMode = false
export function setDeviceMode(on: boolean): void {
  deviceMode = on
}

// Build the WebSocket URL: the page's own host (Vite proxy in dev, the
// server in prod), or the configured server in the installed app.
function buildWsUrl(): string {
  const base =
    typeof window === 'undefined' ? 'ws://localhost:3333/api/graphql/ws' : `${wsOrigin()}/api/graphql/ws`
  // Guest subscriptions ride the token in the WS upgrade query string
  // (graphql-ws has no header channel; the upgrade is a GET the axum
  // middleware inspects).
  if (guestToken) return `${base}?st=${encodeURIComponent(guestToken)}`
  if (deviceMode) return `${base}?device=1`
  // Signed-in users: the server refuses an unauthenticated upgrade.
  const token = currentAccessToken()
  return token ? `${base}?access_token=${encodeURIComponent(token)}` : base
}

const wsClient = createWSClient({
  // Function form so the token (set at GuestView mount, after module
  // load) is reflected when the lazy connection first opens.
  // Wait for the session restore so the first connection carries a token.
  url: async () => {
    await waitForSession()
    return buildWsUrl()
  },
  lazy: true,
  retryAttempts: 5,
})

export const graphqlClient = new Client({
  url: apiUrl('/graphql'),
  // Every HTTP GraphQL request carries the caller's identity: the
  // server refuses anonymous requests. Evaluated per-request (function
  // form) so it picks up the current access token and `setGuestToken`
  // set after mount. The guest surface sends its share token only — a
  // signed-in user opening a link must see the link's scope, which the
  // Bearer path (their own tuples) would not grant.
  fetchOptions: (): RequestInit => {
    if (guestToken) return { headers: { 'X-Share-Token': guestToken } }
    if (deviceMode) return { credentials: requestCredentials(), headers: { 'X-Device': '1' } }
    const token = currentAccessToken()
    return token ? { headers: { Authorization: `Bearer ${token}` } } : {}
  },
  // Force POST for every query. `@urql/core` v5 changed the default from
  // `false` to `"within-url-limit"`, which means small queries are sent
  // as `GET /api/graphql?query=...`. Our backend serves the GraphiQL
  // playground on `GET /api/graphql` (see main.rs), so a GET query comes
  // back as an HTML page that urql then surfaces as a network error whose
  // message is the raw GraphiQL HTML. Pinning `preferGetMethod: false`
  // keeps every query on the POST path where `graphql_handler` lives.
  preferGetMethod: false,
  // Signed-in requests renew an expired access token once and retry.
  // The guest surface has no refresh token: a 401 there means the link
  // expired or was revoked, which <GuestView> handles itself.
  fetch: (input, init) =>
    guestToken
      ? fetch(input, init)
      : deviceMode
        ? deviceGraphqlFetch(input, init)
        : fetchWithRefreshOn401(input, init),
  exchanges: [
    cacheExchange,
    // platform/work-offline — reads kept for, and answered, offline.
    // Guests keep nothing on this device; a paired wall keeps its own
    // vault (lib/offline/deviceVault.ts owns the slot meanwhile).
    vaultExchange({ skip: () => !!guestToken }),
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
