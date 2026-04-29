import { gql } from 'urql'

export const BLOCK_QUERY = gql`
  query Block($id: ID!) {
    block(id: $id) {
      id
      type
      parentId
      sortOrder
      version
      properties
      encryptionTier
      alive
      createdBy
      updatedBy
      createdAt
      updatedAt
    }
  }
`

export const BLOCK_CHANGED_SUBSCRIPTION = gql`
  subscription BlockChanged {
    blockChanged {
      id
      eventType
      blockType
      parentId
      collectionId
    }
  }
`

/**
 * Story 2.3: fetch the direct page-typed children (entries) of a collection.
 * Ordered by sort_order ASC, created_at ASC.
 */
export const COLLECTION_ENTRIES_QUERY = gql`
  query CollectionEntries($collectionId: ID!) {
    collectionEntries(collectionId: $collectionId) {
      id
      type
      parentId
      sortOrder
      version
      properties
      encryptionTier
      alive
      createdBy
      updatedBy
      createdAt
      updatedAt
    }
  }
`

/**
 * Story 2.4: fetch (or lazy-create) the default `collection-view` for
 * a collection.
 *
 * Story 2.9 — kept as a tiny shim for legacy callers (App.tsx fall-back,
 * test mocks). The dispatch path uses `COLLECTION_VIEW_BY_VIEW_TYPE_QUERY`
 * instead. Remove in Story 2.10's polish pass.
 */
export const DEFAULT_COLLECTION_VIEW_QUERY = gql`
  query DefaultCollectionView($collectionId: ID!) {
    defaultCollectionView(collectionId: $collectionId) {
      id
      type
      parentId
      sortOrder
      version
      properties
      encryptionTier
      alive
      createdBy
      updatedBy
      createdAt
      updatedAt
    }
  }
`

/**
 * Story 2.9 — list every alive `collection-view` block under a
 * collection. Drives the `<ViewSwitcher>` tabs.
 */
export const COLLECTION_VIEWS_QUERY = gql`
  query CollectionViews($collectionId: ID!) {
    collectionViews(collectionId: $collectionId) {
      id
      type
      parentId
      sortOrder
      version
      properties
      encryptionTier
      alive
      createdBy
      updatedBy
      createdAt
      updatedAt
    }
  }
`

/**
 * Story 2.9 — get-or-create the `collection-view` block for a given
 * (collection, viewType) pair. Idempotent under concurrency. Lazy-
 * creates with empty filters/sorts/groupBy on first activation per
 * viewType.
 *
 * `viewType` is the GraphQL enum (UPPER_SNAKE_CASE wire format). The
 * frontend canonical representation stays snake_case to match the REST
 * shape; uppercase only for this query argument.
 */
export const COLLECTION_VIEW_BY_VIEW_TYPE_QUERY = gql`
  query CollectionViewByViewType($collectionId: ID!, $viewType: ViewType!) {
    collectionViewByViewType(collectionId: $collectionId, viewType: $viewType) {
      id
      type
      parentId
      sortOrder
      version
      properties
      encryptionTier
      alive
      createdBy
      updatedBy
      createdAt
      updatedAt
    }
  }
`

/**
 * Story 2.10 — title-prefix search over a collection's entries for the
 * Relation cell's popover picker. Server-side paginated; cap at 50.
 * Empty `query` returns the most-recently-updated 50 entries. The
 * `excludeEntryId` optional argument is the self-relation guard —
 * passed when the picker renders inside a row of the same target
 * collection so the source row's id is dropped from the results.
 */
export const SEARCH_COLLECTION_ENTRIES_QUERY = gql`
  query SearchCollectionEntries(
    $collectionId: ID!
    $query: String!
    $limit: Int = 50
    $excludeEntryId: ID
  ) {
    searchCollectionEntries(
      collectionId: $collectionId
      query: $query
      limit: $limit
      excludeEntryId: $excludeEntryId
    ) {
      id
      type
      parentId
      sortOrder
      version
      properties
      encryptionTier
      alive
      createdBy
      updatedBy
      createdAt
      updatedAt
    }
  }
`

/**
 * Story 2.10 — batched id-resolver for Relation chip titles. Caller
 * (TableView's batched useEffect) issues one query per visible-relation
 * set change instead of N per-cell `block(id)` queries. Soft-deleted
 * ids drop silently — caller renders an "Unresolved" chip. Server caps
 * at 200 ids per request; clients should never approach that limit
 * under realistic visible-row counts.
 */
export const BLOCKS_BY_IDS_QUERY = gql`
  query BlocksByIds($ids: [ID!]!) {
    blocksByIds(ids: $ids) {
      id
      type
      parentId
      sortOrder
      version
      properties
      encryptionTier
      alive
      createdBy
      updatedBy
      createdAt
      updatedAt
    }
  }
`

/**
 * Story 2.4: fetch entries with optional filter / sort / group-by.
 * When all three args are empty arrays / null groupBy, the server
 * short-circuits to the Story 2.3 fast path.
 *
 * `$filters` / `$sorts` are non-null lists with default `[]` —
 * matches the server's `Vec<T>` + `#[graphql(default)]` which
 * generates `[FilterInput!]! = []` in the schema. Passing a nullable
 * variable here would be a type mismatch.
 */
export const FILTERED_COLLECTION_ENTRIES_QUERY = gql`
  query FilteredCollectionEntries(
    $collectionId: ID!
    $filters: [FilterInput!]! = []
    $sorts: [SortInput!]! = []
    $groupBy: String
  ) {
    collectionEntries(
      collectionId: $collectionId
      filters: $filters
      sorts: $sorts
      groupBy: $groupBy
    ) {
      id
      type
      parentId
      sortOrder
      version
      properties
      encryptionTier
      alive
      createdBy
      updatedBy
      createdAt
      updatedAt
    }
  }
`

