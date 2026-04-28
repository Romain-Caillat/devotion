import type {
  BehavioralTag,
  Block,
  Decorator,
  PropertyType,
  SelectOption,
  SemanticTag,
  ViewConfig,
  ViewType,
} from './types'
import { graphqlClient } from './graphql'
import {
  BLOCK_QUERY,
  COLLECTION_ENTRIES_QUERY,
  COLLECTION_VIEW_BY_VIEW_TYPE_QUERY,
  COLLECTION_VIEWS_QUERY,
  DEFAULT_COLLECTION_VIEW_QUERY,
  FILTERED_COLLECTION_ENTRIES_QUERY,
} from './queries'

const API_BASE = '/api'

/**
 * Structured error thrown by every REST + GraphQL client call.
 * Carries the backend's error `code` (and optional `orphanProperty`
 * extracted by `error.rs::classify_validation`) so consumers can
 * pattern-match on the code instead of fragile substring-on-message.
 */
export class ApiError extends Error {
  readonly code: string
  readonly orphanProperty?: string

  constructor(message: string, code = 'UNKNOWN_ERROR', orphanProperty?: string) {
    super(message)
    this.name = 'ApiError'
    this.code = code
    this.orphanProperty = orphanProperty
  }
}

/**
 * Extract the `{ code, orphanProperty }` extension pair from a urql
 * error. urql v5 exposes the GraphQL error list as `graphQLErrors`.
 */
function graphqlErrorDetails(err: {
  graphQLErrors?: ReadonlyArray<{
    extensions?: Record<string, unknown>
    message: string
  }>
  message: string
}): { code: string; message: string; orphanProperty?: string } {
  const first = err.graphQLErrors?.[0]
  const ext = first?.extensions ?? {}
  const code = typeof ext.code === 'string' ? ext.code : 'UNKNOWN_ERROR'
  const orphanProperty =
    typeof ext.orphanProperty === 'string' ? ext.orphanProperty : undefined
  const message = first?.message ?? err.message
  return { code, message, orphanProperty }
}

interface RequestOptions extends Omit<RequestInit, 'body'> {
  /**
   * Body to send. Plain objects / arrays are JSON.stringified automatically
   * and `Content-Type: application/json` is added. Pass a `FormData` or
   * `Blob` instance to send a multipart / binary body (the browser sets
   * the appropriate Content-Type with boundary).
   */
  body?: BodyInit | Record<string, unknown> | unknown[] | null
}

/**
 * Canonical wrapper around fetch for the Devotion REST API.
 *
 * Behaviors:
 *   - Prepends `/api` to the url
 *   - Adds `Content-Type: application/json` ONLY when the body is a plain
 *     object/array (so FormData uploads work correctly)
 *   - Unwraps the `{data: ...}` envelope on success and returns `data` typed
 *     as `T`
 *   - Throws an `Error` with the server's `error.message` on non-2xx
 *   - Returns `undefined as T` for 204 No Content responses
 */
/**
 * True for any value `fetch` can accept directly as a body — the browser
 * will set its own Content-Type (with multipart boundary, binary
 * encoding, etc.). Anything else is treated as a plain JSON payload and
 * gets `JSON.stringify` + `application/json` applied.
 */
function isNativeFetchBody(body: unknown): body is BodyInit {
  return (
    body instanceof FormData ||
    body instanceof Blob ||
    body instanceof ArrayBuffer ||
    body instanceof URLSearchParams ||
    typeof body === 'string'
  )
}

async function request<T>(url: string, options: RequestOptions = {}): Promise<T> {
  const { body: rawBody, headers: rawHeaders, ...rest } = options
  const headers = new Headers(rawHeaders)
  let body: BodyInit | null | undefined

  if (rawBody == null) {
    body = rawBody as null | undefined
  } else if (isNativeFetchBody(rawBody)) {
    body = rawBody
  } else {
    body = JSON.stringify(rawBody)
    if (!headers.has('Content-Type')) {
      headers.set('Content-Type', 'application/json')
    }
  }

  const response = await fetch(`${API_BASE}${url}`, { ...rest, headers, body })

  if (response.status === 204) {
    return undefined as T
  }

  // Validate Content-Type before parsing: if the server returned HTML
  // (proxy error page, captive portal, reverse-proxy 502) we want to
  // surface the raw body in the thrown error rather than silently turn
  // `json` into null and claim the request "succeeded with no data".
  // Reproduces the urql v5 bug pattern where a non-JSON 200 was treated
  // as an empty success.
  const contentType = response.headers.get('content-type') ?? ''
  const isJson = contentType.includes('application/json')

  if (!isJson) {
    const text = await response.text().catch(() => '')
    if (!response.ok) {
      throw new ApiError(
        `Request failed (${response.status})${text ? `: ${text.slice(0, 200)}` : ''}`,
        'HTTP_ERROR',
      )
    }
    throw new ApiError(
      `Unexpected non-JSON response (${response.status}, ${contentType || 'no content-type'})`,
      'HTTP_ERROR',
    )
  }

  const json = await response.json().catch(() => null)
  if (!response.ok) {
    const message = json?.error?.message ?? `Request failed (${response.status})`
    const code = typeof json?.error?.code === 'string' ? json.error.code : 'UNKNOWN_ERROR'
    const orphan =
      typeof json?.error?.details?.orphanProperty === 'string'
        ? json.error.details.orphanProperty
        : undefined
    throw new ApiError(message, code, orphan)
  }
  return (json?.data ?? (json as unknown)) as T
}

export function createPage(): Promise<Block> {
  return request<Block>('/blocks/pages', { method: 'POST' })
}

export function createDatabase(): Promise<Block> {
  return request<Block>('/blocks/collections', { method: 'POST' })
}

export interface PropertyTagOptions {
  semanticTags?: SemanticTag[]
  decorators?: Decorator[]
  behavioralTags?: BehavioralTag[]
}

export function addProperty(
  collectionId: string,
  name: string,
  type: PropertyType,
  options?: PropertyTagOptions,
): Promise<Block> {
  // Omit empty tag arrays so the wire payload stays bit-identical to
  // Story 2.1 when no tags are provided — backend `skip_serializing_if`
  // mirrors this behavior, and existing tests assert the minimal shape.
  const body: Record<string, unknown> = { name, type }
  if (options?.semanticTags?.length) body.semanticTags = options.semanticTags
  if (options?.decorators?.length) body.decorators = options.decorators
  if (options?.behavioralTags?.length) body.behavioralTags = options.behavioralTags

  return request<Block>(`/blocks/${collectionId}/properties`, {
    method: 'POST',
    body,
  })
}

export function updatePropertyTags(
  collectionId: string,
  name: string,
  tags: {
    semanticTags: SemanticTag[]
    decorators: Decorator[]
    behavioralTags: BehavioralTag[]
  },
): Promise<Block> {
  return request<Block>(`/blocks/${collectionId}/properties`, {
    method: 'PATCH',
    body: { name, ...tags },
  })
}

export function getPage(id: string): Promise<Block> {
  return request<Block>(`/blocks/${id}`)
}

export function updateBlock(
  id: string,
  properties: Record<string, unknown>,
): Promise<Block> {
  return request<Block>(`/blocks/${id}`, {
    method: 'PATCH',
    body: { properties },
  })
}

export function deleteBlock(id: string): Promise<void> {
  return request<void>(`/blocks/${id}`, { method: 'DELETE' })
}

export function listPageTree(): Promise<Block[]> {
  return request<Block[]>('/blocks/pages/tree')
}

// GraphQL query functions
//
// All read-side GraphQL queries below are pinned to `requestPolicy:
// 'network-only'`. The default urql policy is `cache-first`, which
// returned stale results after a back-navigation: mutations that touch
// the same blocks are sent over REST (createEntry, updateEntryValues,
// updateViewConfig, updatePropertyOptions, ...) and therefore never
// invalidate urql's document cache. When DatabaseView remounts after
// navigating to a child page and back, the cache-first read returned
// the pre-mutation data and the user only saw the freshest schema /
// entries / view config after a hard reload. `network-only` forces
// every initial mount fetch to hit the server, which is the same
// guarantee REST gives us — at the cost of one extra round-trip per
// mount. Realtime subscriptions (`useBlockChangeSubscription`) keep
// open views up to date during the session, so the cache buys nothing
// here either way.
export async function getBlockGql(id: string): Promise<Block> {
  const result = await graphqlClient
    .query(BLOCK_QUERY, { id }, { requestPolicy: 'network-only' })
    .toPromise()
  if (result.error) {
    const d = graphqlErrorDetails(result.error)
    throw new ApiError(d.message, d.code, d.orphanProperty)
  }
  if (!result.data?.block) throw new ApiError('Block not found', 'NOT_FOUND')
  return result.data.block as Block
}

/**
 * Story 2.3 entry values, keyed by property name (canonical casing from
 * the parent collection's schema). Matches the backend `properties.values`
 * JSONB shape. The key is absent on the wire when empty.
 */
export type EntryValues = Record<string, unknown>

/**
 * Story 2.3: create a new database entry (`page`-typed block) under a
 * collection. Omit `title` when undefined to let the backend fall back to
 * "Untitled"; the empty `values` map is dropped on the wire so the
 * request is bit-identical to a plain page creation when no cells are
 * filled.
 */
export function createEntry(
  collectionId: string,
  body: { title?: string; values?: EntryValues } = {},
): Promise<Block> {
  const payload: Record<string, unknown> = {}
  if (body.title !== undefined) payload.title = body.title
  if (body.values && Object.keys(body.values).length > 0) {
    payload.values = body.values
  }
  return request<Block>(`/blocks/${collectionId}/entries`, {
    method: 'POST',
    body: payload,
  })
}

/**
 * Story 2.3: partial update of an entry's values map. Keys with a `null`
 * value delete the cell; keys absent from the map are preserved on the
 * server side.
 */
export function updateEntryValues(
  entryId: string,
  values: EntryValues,
): Promise<Block> {
  return request<Block>(`/blocks/${entryId}/values`, {
    method: 'PATCH',
    body: { values },
  })
}

/**
 * Story 2.3: fetch the direct page-typed children (entries) of a
 * collection via the GraphQL `collectionEntries` resolver. Ordered by
 * `sort_order ASC, created_at ASC` on the server.
 */
export async function listCollectionEntries(collectionId: string): Promise<Block[]> {
  const result = await graphqlClient
    .query(COLLECTION_ENTRIES_QUERY, { collectionId }, { requestPolicy: 'network-only' })
    .toPromise()
  if (result.error) {
    const d = graphqlErrorDetails(result.error)
    throw new ApiError(d.message, d.code, d.orphanProperty)
  }
  const entries = result.data?.collectionEntries
  if (!Array.isArray(entries)) {
    throw new ApiError('collectionEntries: unexpected shape', 'UNEXPECTED_RESPONSE')
  }
  return entries as Block[]
}

/**
 * Story 2.4: fetch (or lazy-create) the default `collection-view`
 * block for a collection. Persistent filter/sort/groupBy lives on
 * this block's `properties`.
 */
export async function getDefaultCollectionView(collectionId: string): Promise<Block> {
  const result = await graphqlClient
    .query(
      DEFAULT_COLLECTION_VIEW_QUERY,
      { collectionId },
      { requestPolicy: 'network-only' },
    )
    .toPromise()
  if (result.error) {
    const d = graphqlErrorDetails(result.error)
    throw new ApiError(d.message, d.code, d.orphanProperty)
  }
  const view = result.data?.defaultCollectionView
  if (!view) throw new ApiError('defaultCollectionView: unexpected shape', 'UNEXPECTED_RESPONSE')
  return view as Block
}

/**
 * Story 2.4: fetch entries with filter / sort / group-by applied
 * server-side. Always sends `filters` and `sorts` as arrays (empty
 * when no config is active) so the GraphQL operation's `$filters: [
 * FilterInput!]` variable never receives a literal `null` — urql
 * rejects that against the non-null inner type. The server fast-path
 * branches on `filters.is_empty() && sorts.is_empty() && group_by.is_none()`
 * so empty arrays still trigger the Story 2.3 codepath.
 */
export async function listFilteredCollectionEntries(
  collectionId: string,
  config: ViewConfig,
): Promise<Block[]> {
  // GraphQL enum wire format is SHOUTY_SNAKE_CASE (async-graphql
  // default). Our canonical frontend representation is snake_case to
  // match the REST PATCH serde shape; uppercase only on the wire.
  const variables = {
    collectionId,
    filters: config.filters.map((f) => ({
      property: f.property,
      operator: f.operator.toUpperCase(),
      value: f.value === undefined ? null : f.value,
    })),
    sorts: config.sorts.map((s) => ({
      property: s.property,
      direction: s.direction.toUpperCase(),
    })),
    groupBy: config.groupBy,
  }

  const result = await graphqlClient
    .query(FILTERED_COLLECTION_ENTRIES_QUERY, variables, {
      requestPolicy: 'network-only',
    })
    .toPromise()
  if (result.error) {
    const d = graphqlErrorDetails(result.error)
    throw new ApiError(d.message, d.code, d.orphanProperty)
  }
  const entries = result.data?.collectionEntries
  if (!Array.isArray(entries)) {
    throw new ApiError('collectionEntries: unexpected shape', 'UNEXPECTED_RESPONSE')
  }
  return entries as Block[]
}

/**
 * Story 2.4: persist a view block's filter / sort / group-by
 * configuration. Empty arrays / null groupBy clear any prior state.
 * Story 2.5: `viewType` is included on every call — the backend's
 * strip-then-merge helper now also includes `viewType` in the strip
 * list, so clients MUST always send the full config shape.
 */
export function updateViewConfig(viewId: string, config: ViewConfig): Promise<Block> {
  return request<Block>(`/blocks/${viewId}/view-config`, {
    method: 'PATCH',
    body: {
      viewType: config.viewType,
      filters: config.filters,
      sorts: config.sorts,
      groupBy: config.groupBy,
    },
  })
}

/**
 * Story 2.9 — list every alive `collection-view` block under a
 * collection. Drives the `<ViewSwitcher>` tabs.
 */
export async function getCollectionViews(collectionId: string): Promise<Block[]> {
  const result = await graphqlClient
    .query(COLLECTION_VIEWS_QUERY, { collectionId }, { requestPolicy: 'network-only' })
    .toPromise()
  if (result.error) {
    const d = graphqlErrorDetails(result.error)
    throw new ApiError(d.message, d.code, d.orphanProperty)
  }
  const views = result.data?.collectionViews
  if (!Array.isArray(views)) {
    throw new ApiError('collectionViews: unexpected shape', 'UNEXPECTED_RESPONSE')
  }
  return views as Block[]
}

/**
 * Story 2.9 — get-or-create the `collection-view` block for a given
 * (collection, viewType) pair. Idempotent under concurrency: two
 * parallel callers converge on a single backend INSERT.
 *
 * The GraphQL enum is UPPER_SNAKE_CASE on the wire (async-graphql
 * default). Frontend canonical is snake_case (`'kanban'` etc.) — we
 * uppercase here to match the schema-level enum.
 */
export async function getOrCreateCollectionViewByViewType(
  collectionId: string,
  viewType: ViewType,
): Promise<Block> {
  const result = await graphqlClient
    .query(
      COLLECTION_VIEW_BY_VIEW_TYPE_QUERY,
      { collectionId, viewType: viewType.toUpperCase() },
      { requestPolicy: 'network-only' },
    )
    .toPromise()
  if (result.error) {
    const d = graphqlErrorDetails(result.error)
    throw new ApiError(d.message, d.code, d.orphanProperty)
  }
  const view = result.data?.collectionViewByViewType
  if (!view) {
    throw new ApiError(
      'collectionViewByViewType: unexpected shape',
      'UNEXPECTED_RESPONSE',
    )
  }
  return view as Block
}

/**
 * Story 2.9 — persist the user's last-active view tab on the parent
 * collection. The backend's strip-then-merge preserves every other
 * `properties` key (schema, etc) — only `activeViewType` is rewritten.
 */
export function setActiveViewType(collectionId: string, viewType: ViewType): Promise<Block> {
  return request<Block>(`/blocks/${collectionId}/active-view`, {
    method: 'PATCH',
    body: { activeViewType: viewType },
  })
}

/**
 * Story 2.5: replace a Select property's option list on a collection.
 * The rename-cascade (same id, new name) runs inside the backend's
 * locked transaction — stored cells get rewritten atomically.
 */
export function updatePropertyOptions(
  collectionId: string,
  name: string,
  options: SelectOption[],
): Promise<Block> {
  return request<Block>(`/blocks/${collectionId}/property-options`, {
    method: 'PATCH',
    body: { name, options },
  })
}

export function movePage(
  id: string,
  parentId: string | null,
  sortOrder: number,
): Promise<Block> {
  return request<Block>(`/blocks/${id}/move`, {
    method: 'PATCH',
    body: { parentId, sortOrder },
  })
}

export function duplicatePage(id: string): Promise<Block> {
  return request<Block>(`/blocks/${id}/duplicate`, { method: 'POST' })
}

export function searchPages(query: string): Promise<Block[]> {
  const q = encodeURIComponent(query)
  return request<Block[]>(`/blocks/pages/search?q=${q}`)
}

export function listTrashedPages(): Promise<Block[]> {
  return request<Block[]>('/blocks/trash')
}

export function restorePage(id: string): Promise<Block> {
  return request<Block>(`/blocks/${id}/restore`, { method: 'POST' })
}

export function permanentDeleteBlock(id: string): Promise<void> {
  return request<void>(`/blocks/${id}/permanent`, { method: 'DELETE' })
}

export interface UnfurlResult {
  url: string
  title: string | null
  description: string | null
  image: string | null
  favicon: string | null
  siteName: string | null
}

export function unfurlUrl(url: string): Promise<UnfurlResult> {
  return request<UnfurlResult>(`/unfurl?url=${encodeURIComponent(url)}`)
}

export interface FileMetadata {
  id: string
  filename: string
  mimeType: string
  sizeBytes: number
  storagePath: string
  uploadedBy: string | null
  createdAt: string
}

export function uploadFile(file: File): Promise<FileMetadata> {
  const formData = new FormData()
  formData.append('file', file)
  return request<FileMetadata>('/files/upload', {
    method: 'POST',
    body: formData,
  })
}

export function fileUrl(id: string): string {
  return `${API_BASE}/files/${id}`
}
